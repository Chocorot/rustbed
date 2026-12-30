//! What players say, and the lines that tell them what happens. All that a
//! player typed or is called goes through `format::clean` and into a `Text`,
//! never into markup.

use valence::message::ChatMessageEvent;
use valence::prelude::*;

use super::combat::Cause;
use super::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply, Sender,
};
use super::dragons::DragonStruck;
use super::format;
use super::matches::{EndReason, Match, Phase};
use super::party::Parties;
use super::player::{Life, Player};
use super::records::MatchLog;
use super::signals::*;
use super::stats::Profile;
use crate::bot::Bot;
use crate::config::{Chat, Gameplay, Rewards, Say, Texts, TimelineStep, Values};

/// What a player has said lately.
#[derive(Component, Default)]
struct Guard {
    /// Messages still allowed, in ticks.
    used_until: i64,
    last: String,
    last_at: i64,
    shout_from: i64,
    /// The last one they wrote to, or heard from, alone.
    partner: Option<Entity>,
}

impl Guard {
    /// Whether a message may go out now.
    fn allow(&mut self, rules: &Chat, text: &str, tick: i64) -> Result<(), Say> {
        if text == self.last && tick - self.last_at < rules.repeat_ticks {
            return Err(Say::ChatSaidAlready);
        }
        if self.used_until.max(tick) - tick > (rules.burst - 1) * rules.pace_ticks {
            return Err(Say::ChatTooQuick);
        }
        self.used_until = self.used_until.max(tick) + rules.pace_ticks;
        self.last = text.to_owned();
        self.last_at = tick;
        Ok(())
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Audience<'w, 's> {
    matches: Query<'w, 's, &'static Match>,
    clients: Query<'w, 's, &'static mut Client, Without<Despawned>>,
}

impl Audience<'_, '_> {
    /// An empty text is one that the host does not want.
    fn one(&mut self, player: Entity, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Ok(mut client) = self.clients.get_mut(player) {
            client.send_chat_message(text.to_owned());
        }
    }

    fn all(&mut self, id: Entity, text: &str) {
        let Ok(game) = self.matches.get(id) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        for player in game.audience() {
            if let Ok(mut client) = self.clients.get_mut(player) {
                client.send_chat_message(text.to_owned());
            }
        }
    }
}

/// Names as chat writes them.
#[derive(bevy_ecs::system::SystemParam)]
struct Names<'w, 's> {
    texts: Res<'w, Texts>,
    rewards: Res<'w, Rewards>,
    people: Query<'w, 's, (&'static Username, &'static Player, Option<&'static Profile>)>,
    matches: Query<'w, 's, &'static Match>,
}

impl Names<'_, '_> {
    fn is(&self, player: Entity, name: &str) -> bool {
        let found = self.people.get(player);
        found.is_ok_and(|(own, ..)| own.0.eq_ignore_ascii_case(name))
    }

    /// The name in its team's color, or gray for one without a team or out for
    /// good.
    fn colored(&self, player: Entity) -> String {
        match self.people.get(player) {
            Ok((name, state, _)) if state.life == Life::Eliminated => {
                format!("§7{}", format::clean(&name.0, 16))
            }
            _ => self.in_team(player),
        }
    }

    /// The name in its team's color, also of someone who has just gone out.
    fn in_team(&self, player: Entity) -> String {
        let Ok((name, state, _)) = self.people.get(player) else {
            return "§7Someone".into();
        };
        let team = state.match_id.and_then(|id| {
            let game = self.matches.get(id).ok()?;
            Some(format::code(game.base(state.team?).color))
        });
        let name = format::clean(&name.0, 16);
        format!("§{}{name}", team.unwrap_or('7'))
    }

    /// Level, title, team and name, as they begin a message.
    fn full(&self, player: Entity) -> String {
        let Ok((name, state, profile)) = self.people.get(player) else {
            return String::new();
        };
        let prefix = profile.map_or_else(String::new, |profile| {
            profile.prefix(&self.texts, &self.rewards)
        });
        let name = format::clean(&name.0, 16);
        let team = state.match_id.and_then(|id| {
            let game = self.matches.get(id).ok()?;
            let team = state.team.filter(|_| state.life != Life::Eliminated);
            Some(game.base(team?).color)
        });
        match team {
            Some(color) => {
                let values: Values = &[
                    ("prefix", &prefix),
                    ("color", &format::color(color)),
                    ("team", &color.name().to_uppercase()),
                    ("player", &name),
                ];
                self.texts.say(Say::NameChatTeam, values)
            }
            None => {
                let values: Values = &[("prefix", &prefix), ("player", &name)];
                self.texts.say(Say::NameLobby, values)
            }
        }
    }
}

fn add_guard(mut commands: Commands, players: Query<Entity, Added<Player>>) {
    for player in &players {
        commands.entity(player).insert(Guard::default());
    }
}

/// Where a message goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Channel {
    /// To those near: the lobby, the queue or the team.
    Near,
    Shout,
    Party,
    /// To one player, by name.
    Private,
    /// To the one they last talked with.
    Reply,
}

/// Who a player's message reaches, and how it begins. `shout` asks for
/// everyone in the match.
fn route(
    speaker: Entity,
    player: &Player,
    shout: bool,
    matches: &Query<&Match>,
    players: &Query<(Entity, &Player), Without<Despawned>>,
) -> (Vec<Entity>, Option<Say>) {
    let Some(game) = player.match_id.and_then(|id| matches.get(id).ok()) else {
        let lobby = players.iter().filter(|(_, p)| p.match_id.is_none());
        return (lobby.map(|(entity, _)| entity).collect(), None);
    };
    let everyone = || game.audience().collect::<Vec<_>>();
    let members = || players.iter_many(game.audience());
    if !matches!(game.phase, Phase::Playing { .. }) {
        return (everyone(), None);
    }
    if player.life == Life::Eliminated {
        let watching = members().filter(|(_, p)| p.life == Life::Eliminated);
        return (
            watching.map(|(entity, _)| entity).collect(),
            Some(Say::ChatTagSpectator),
        );
    }
    if game.mode.team_size() == 1 {
        return (everyone(), None);
    }
    if shout {
        return (everyone(), Some(Say::ChatTagShout));
    }
    let team = members().filter(|(entity, p)| *entity == speaker || p.team == player.team);
    (
        team.map(|(entity, _)| entity).collect(),
        Some(Say::ChatTagTeam),
    )
}

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn talk(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    parties: Res<Parties>,
    mut typed: EventReader<ChatMessageEvent>,
    mut invoked: EventReader<CommandInvoked>,
    mut guards: Query<&mut Guard>,
    matches: Query<&Match>,
    players: Query<(Entity, &Player), Without<Despawned>>,
    names: Names,
    mut clients: Query<&mut Client, Without<Despawned>>,
) {
    let tick = server.current_tick();
    let texts = &names.texts;
    let rules = &gameplay.chat;
    let said = typed
        .read()
        .map(|event| (event.client, event.message.to_string(), Channel::Near));
    let sent = invoked.read().filter_map(|command| {
        let (channel, words) = match (command.name, command.args.split_first()) {
            ("shout", _) => (Channel::Shout, &command.args[..]),
            ("party", Some((word, rest))) if word == "chat" => (Channel::Party, rest),
            ("msg", _) => (Channel::Private, &command.args[..]),
            ("reply", _) => (Channel::Reply, &command.args[..]),
            _ => return None,
        };
        Some((command.sender.player()?, words.join(" "), channel))
    });
    for (speaker, message, channel) in said.chain(sent) {
        let shout = channel == Channel::Shout;
        let Ok((_, player)) = players.get(speaker) else {
            continue;
        };
        // A private message begins with a name.
        let (to, message) = match message.split_once(' ') {
            Some((name, rest)) if channel == Channel::Private => (name, rest),
            _ => ("", message.as_str()),
        };
        let text = format::clean(message, rules.longest);
        let Ok(mut guard) = guards.get_mut(speaker) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let mut tell = |player: Entity, line: String| {
            if line.is_empty() {
                return;
            }
            if let Ok(mut client) = clients.get_mut(player) {
                client.send_chat_message(line);
            }
        };
        if shout {
            let team_match = player.alive().is_some_and(|seat| {
                matches
                    .get(seat.id)
                    .is_ok_and(|g| g.playing() && g.mode.team_size() > 1)
            });
            if !team_match {
                tell(speaker, texts.say(Say::ChatShoutOnlyTeams, &[]));
                continue;
            }
            if tick < guard.shout_from {
                let wait = (guard.shout_from - tick + 19) / 20;
                tell(
                    speaker,
                    texts.say(Say::ChatShoutWait, &[("seconds", &wait)]),
                );
                continue;
            }
        }
        let party = parties.of(speaker);
        if channel == Channel::Party && party.is_none() {
            tell(speaker, "§cYou are not in a party.".into());
            continue;
        }
        let mut partner = None;
        if matches!(channel, Channel::Private | Channel::Reply) {
            let named = |(entity, _): &(Entity, &Player)| match channel {
                Channel::Reply => guard.partner == Some(*entity),
                _ => names.is(*entity, to),
            };
            partner = players.iter().find(named).map(|(entity, _)| entity);
            let why = match partner {
                Some(partner) if partner == speaker => "§cYou cannot write to yourself.".into(),
                Some(_) => String::new(),
                None if channel == Channel::Private => {
                    format!("§c{} is not online.", format::clean(to, 16))
                }
                None if guard.partner.is_some() => "§cThey are not online any more.".into(),
                None => "§cNobody has written to you yet.".into(),
            };
            if !why.is_empty() {
                tell(speaker, why);
                continue;
            }
        }
        if let Err(why) = guard.allow(rules, &text, tick) {
            tell(speaker, texts.say(why, &[]));
            continue;
        }
        if shout {
            guard.shout_from = tick + rules.shout_ticks;
        }
        if let Some(partner) = partner {
            // Not for the log either.
            for (to, say, about) in [
                (speaker, Say::ChatPrivateTo, partner),
                (partner, Say::ChatPrivateFrom, speaker),
            ] {
                let values: Values = &[("name", &names.full(about)), ("message", &text)];
                tell(to, texts.say(say, values));
            }
            guard.partner = Some(partner);
            if let Ok(mut guard) = guards.get_mut(partner) {
                guard.partner = Some(speaker);
            }
            continue;
        }
        if let Some(party) = party.filter(|_| channel == Channel::Party) {
            // Not for the log: it is between them.
            let values: Values = &[("name", &names.full(speaker)), ("message", &text)];
            let line = texts.say(Say::ChatParty, values);
            for player in party.online() {
                tell(player, line.clone());
            }
            continue;
        }
        let (to, tag) = route(speaker, player, shout, &matches, &players);
        let tag = tag.map_or_else(String::new, |tag| texts.say(tag, &[]));
        let values: Values = &[
            ("tag", &tag),
            ("name", &names.full(speaker)),
            ("message", &text),
        ];
        let line = texts.say(Say::ChatLine, values);
        tracing::info!(target: "chat", "{}", format::clean(&line, 200));
        for player in to {
            tell(player, line.clone());
        }
    }
}

type Newcomer = (Added<Player>, Without<Bot>);
type Quitter = (Added<Despawned>, Without<Bot>);

/// Lines about who comes and goes. Bots do so without a word.
fn comings(
    texts: Res<Texts>,
    joined: Query<(Entity, &Username), Newcomer>,
    quit: Query<(Entity, &Username, &Player), Quitter>,
    players: Query<(Entity, &Player), Without<Despawned>>,
    mut audience: Audience,
) {
    let lobby = || players.iter().filter(|(_, p)| p.match_id.is_none());
    for (newcomer, name) in &joined {
        let name = format::clean(&name.0, 16);
        let text = texts.say(Say::MsgJoinedLobby, &[("player", &name)]);
        for (other, _) in lobby().filter(|(other, _)| *other != newcomer) {
            audience.one(other, &text);
        }
    }
    for (_, name, player) in &quit {
        if player.match_id.is_none() {
            let name = format::clean(&name.0, 16);
            let text = texts.say(Say::MsgLeftServer, &[("player", &name)]);
            for (other, _) in lobby() {
                audience.one(other, &text);
            }
        }
    }
}

/// Gray for the lines of an answer that have no color of their own.
fn toned(text: &str) -> String {
    let lines = text.split('\n').map(|line| {
        if line.is_empty() || line.starts_with('§') {
            line.to_owned()
        } else {
            format!("§7{line}")
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Answers to commands, for players and the console.
fn replies(mut replies: EventReader<Reply>, mut audience: Audience) {
    for reply in replies.read().filter(|reply| !reply.text.is_empty()) {
        match reply.to {
            Sender::Player(player) => {
                let mut text = Text::text(toned(&reply.text));
                for (label, command) in &reply.buttons {
                    let label = Text::text(label.clone());
                    text = text + " " + label.on_click_run_command(command.clone());
                }
                if let Ok(mut client) = audience.clients.get_mut(player) {
                    client.send_chat_message(text);
                }
            }
            Sender::Console => {
                for line in reply.text.split('\n') {
                    tracing::info!(target: "console", "{}", format::plain(line));
                }
            }
        }
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Queueing<'w, 's> {
    joined: EventReader<'w, 's, PlayerJoinedMatch>,
    left: EventReader<'w, 's, PlayerLeft>,
    started: EventReader<'w, 's, CountdownStarted>,
    cancelled: EventReader<'w, 's, CountdownCancelled>,
    rejoined: EventReader<'w, 's, PlayerRejoined>,
}

fn queue(
    mut events: Queueing,
    everyone: Query<&Username>,
    gone: Query<(), With<Despawned>>,
    bots: Query<(), With<Bot>>,
    mut audience: Audience,
    names: Names,
) {
    let texts = &names.texts;
    let name = |player| {
        everyone
            .get(player)
            .map_or_else(|_| "Someone".into(), |n| format::clean(&n.0, 16))
    };
    for event in events.joined.read() {
        let values: Values = &[
            ("player", &name(event.player)),
            ("players", &event.count),
            ("capacity", &event.capacity),
        ];
        audience.all(event.id, &texts.say(Say::MsgJoinedMatch, values));
    }
    for event in events.left.read().filter(|e| !bots.contains(e.player)) {
        let playing = audience.matches.get(event.id).is_ok_and(Match::playing);
        let (say, who) = if playing && gone.contains(event.player) {
            (Say::MsgDisconnected, names.colored(event.player))
        } else if playing {
            (Say::MsgLeftMatch, names.colored(event.player))
        } else {
            (Say::MsgLeftQueue, name(event.player))
        };
        audience.all(event.id, &texts.say(say, &[("player", &who)]));
    }
    for event in events.rejoined.read() {
        let who = names.colored(event.player);
        audience.all(event.id, &texts.say(Say::MsgRejoined, &[("player", &who)]));
    }
    for event in events.cancelled.read() {
        audience.all(event.id, &texts.say(Say::MsgStartCancelled, &[]));
    }
    for event in events.started.read() {
        let text = texts.say(Say::MsgStarting, &[("seconds", &event.seconds)]);
        audience.all(event.id, &text);
    }
}

/// The line about a death. `pick` chooses among the ways of saying it.
fn death_line(
    texts: &Texts,
    cause: Cause,
    victim: &str,
    killer: Option<&str>,
    pick: usize,
) -> String {
    let (blamed, alone) = match cause {
        Cause::Melee => (Say::DeathMeleeBy, Say::DeathMelee),
        Cause::Void => (Say::DeathVoidBy, Say::DeathVoid),
        Cause::Fall => (Say::DeathFallBy, Say::DeathFall),
        Cause::Projectile => (Say::DeathShotBy, Say::DeathShot),
        Cause::Mob => (Say::DeathMobBy, Say::DeathMob),
        Cause::Explosion => (Say::DeathExplosionBy, Say::DeathExplosion),
        Cause::Fire => (Say::DeathFireBy, Say::DeathFire),
        Cause::Operator => (Say::DeathSmite, Say::DeathSmite),
    };
    match killer {
        Some(killer) => texts.pick(blamed, pick, &[("player", &victim), ("killer", &killer)]),
        None => texts.pick(alone, pick, &[("player", &victim)]),
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Fighting<'w, 's> {
    died: EventReader<'w, 's, PlayerDied>,
    beds: EventReader<'w, 's, BedBroken>,
    out: EventReader<'w, 's, TeamEliminated>,
    reached: EventReader<'w, 's, TimelineReached>,
    ended: EventReader<'w, 's, MatchEnded>,
}

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn match_events(
    server: Res<Server>,
    mut events: Fighting,
    names: Names,
    logs: Query<&MatchLog>,
    struck: Query<&DragonStruck>,
    mut audience: Audience,
) {
    let tick = server.current_tick();
    let texts = &names.texts;
    for (index, event) in events.died.read().enumerate() {
        let victim = names.in_team(event.victim);
        let dragon = struck.get(event.victim).is_ok_and(|s| tick - s.0 <= 40);
        let killer = event.killer.filter(|k| *k != event.victim);
        let killer = killer.map(|killer| names.in_team(killer));
        let pick = tick as usize + index + event.victim.index() as usize;
        let mut line = if dragon && killer.is_none() {
            texts.pick(Say::DeathDragon, pick, &[("player", &victim)])
        } else {
            death_line(texts, event.cause, &victim, killer.as_deref(), pick)
        };
        if event.final_kill && !line.is_empty() {
            line.push_str(&texts.say(Say::DeathFinalKill, &[]));
        }
        audience.all(event.id, &line);
    }
    for event in events.beds.read() {
        let Ok(game) = audience.matches.get(event.id) else {
            continue;
        };
        let color = game.base(event.team).color;
        let values: Values = &[
            ("team", &format::team(color)),
            (
                "how",
                &texts.pick(Say::MsgBedWays, tick as usize + event.team, &[]),
            ),
            ("player", &names.colored(event.breaker)),
        ];
        audience.all(event.id, &texts.say(Say::MsgBedDestroyed, values));
    }
    for event in events.out.read() {
        let Ok(game) = audience.matches.get(event.id) else {
            continue;
        };
        let team = format::team(game.base(event.team).color);
        let line = texts.say(Say::MsgTeamEliminated, &[("team", &team)]);
        audience.all(event.id, &line);
    }
    for event in events.reached.read() {
        let say = match event.step {
            TimelineStep::DiamondTwo => Say::MsgDiamondTwo,
            TimelineStep::DiamondThree => Say::MsgDiamondThree,
            TimelineStep::EmeraldTwo => Say::MsgEmeraldTwo,
            TimelineStep::EmeraldThree => Say::MsgEmeraldThree,
            TimelineStep::BedsGone => Say::MsgBedsGone,
            TimelineStep::SuddenDeath => Say::MsgSuddenDeath,
            TimelineStep::TimeUp => Say::MsgTimeUp,
        };
        audience.all(event.id, &texts.say(say, &[]));
    }
    for event in events.ended.read() {
        let result = match (event.reason, event.winner) {
            (EndReason::TimeUp, _) => texts.say(Say::ResultTimeUp, &[]),
            (_, None) => texts.say(Say::ResultAllOut, &[]),
            (_, Some(team)) => {
                let Ok(game) = audience.matches.get(event.id) else {
                    continue;
                };
                let base = game.base(team);
                let team = format!("{}§l{}", format::color(base.color), base.name());
                texts.say(Say::ResultWon, &[("team", &team)])
            }
        };
        let best = logs.get(event.id).map(|log| log.top_killers(3));
        let best = best.unwrap_or_default().into_iter();
        let killers = best
            .zip(["1st", "2nd", "3rd"])
            .map(|((tally, kills), place)| {
                let name = format::clean(&tally.name, 16);
                let values: Values = &[("place", &place), ("player", &name), ("kills", &kills)];
                texts.say(Say::ResultKiller, values)
            });
        let killers: Vec<_> = killers.collect();
        let mut lines = Vec::new();
        for line in texts.templates(Say::ResultLines) {
            if line.uses(&["killers"]) {
                lines.extend_from_slice(&killers);
            } else {
                lines.push(Texts::fill(line, &[("result", &result)]));
            }
        }
        // One text, whose empty lines are kept.
        let text = lines.join("\n");
        for &(player, _) in &event.players {
            audience.one(player, &text);
        }
    }
}

fn shopping(
    texts: Res<Texts>,
    mut bought: EventReader<Purchased>,
    mut upgraded: EventReader<UpgradeBought>,
    mut refused: EventReader<PurchaseRefused>,
    mut audience: Audience,
) {
    for event in refused.read() {
        let text = match &event.refusal {
            Refusal::Unknown => texts.say(Say::MsgNoSuchItem, &[]),
            Refusal::TooFar => texts.say(Say::MsgTooFar, &[]),
            Refusal::CannotAfford(currency, short) => {
                let values: Values = &[("currency", currency), ("amount", short)];
                texts.say(Say::MsgCannotAfford, values)
            }
            Refusal::AlreadyOwned => texts.say(Say::MsgAlreadyOwned, &[]),
            Refusal::NoRoom => texts.say(Say::MsgNoRoom, &[]),
        };
        audience.one(event.player, &text);
    }
    let bought = bought.read().map(|event| (event.player, &event.name));
    let upgraded = upgraded.read().map(|event| (event.player, &event.name));
    for (player, name) in bought.chain(upgraded) {
        let text = texts.say(Say::MsgPurchased, &[("item", name)]);
        audience.one(player, &text);
    }
}

pub(super) fn plugin(app: &mut App) {
    let shout = CommandSpec::new("shout", Permission::Player, Args::Text("message"));
    let msg = CommandSpec::new("msg", Permission::Player, Args::PlayerText("message", true));
    let reply = CommandSpec::new("reply", Permission::Player, Args::Text("message"));
    app.add_command(shout.aliases(&[("ac", "")]))
        .add_command(msg.aliases(&[("w", ""), ("tell", "")]))
        .add_command(reply.aliases(&[("r", "")]))
        .add_systems(
            Update,
            (
                add_guard,
                talk,
                replies,
                queue,
                match_events,
                shopping,
                comings,
            )
                .chain()
                .in_set(super::LookSet::Show),
        );
}

#[cfg(test)]
mod tests;
