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
use crate::config::TimelineStep;

/// The longest message.
const LENGTH: usize = 100;
/// A player may send this many messages at once, then one every `PACE` ticks.
const BURST: i64 = 3;
const PACE: i64 = 20;
/// Ticks within which the same line is refused.
const REPEAT: i64 = 100;
const SHOUT_TICKS: i64 = 600;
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
    fn allow(&mut self, text: &str, tick: i64) -> Result<(), &'static str> {
        if text == self.last && tick - self.last_at < REPEAT {
            return Err("§cYou already said that.");
        }
        if self.used_until.max(tick) - tick > (BURST - 1) * PACE {
            return Err("§cYou are sending messages too quickly.");
        }
        self.used_until = self.used_until.max(tick) + PACE;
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
    fn one(&mut self, player: Entity, text: impl Into<String>) {
        if let Ok(mut client) = self.clients.get_mut(player) {
            client.send_chat_message(text.into());
        }
    }

    fn all(&mut self, id: Entity, text: &str) {
        let Ok(game) = self.matches.get(id) else {
            return;
        };
        for &player in &game.roster {
            if let Ok(mut client) = self.clients.get_mut(player) {
                client.send_chat_message(text.to_owned());
            }
        }
    }
}

/// Names as chat writes them.
#[derive(bevy_ecs::system::SystemParam)]
struct Names<'w, 's> {
    people: Query<'w, 's, (&'static Username, &'static Player, Option<&'static Profile>)>,
    matches: Query<'w, 's, &'static Match>,
}

impl Names<'_, '_> {
    fn is(&self, player: Entity, name: &str) -> bool {
        let found = self.people.get(player);
        found.is_ok_and(|(own, ..)| own.0.eq_ignore_ascii_case(name))
    }

    /// The name in its team's color, or gray.
    fn colored(&self, player: Entity) -> String {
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
        let prefix = profile.map_or_else(String::new, Profile::prefix);
        let name = format::clean(&name.0, 16);
        let team = state.match_id.and_then(|id| {
            let game = self.matches.get(id).ok()?;
            Some(game.base(state.team?).color)
        });
        match team {
            Some(color) => {
                let code = format::code(color);
                let tag = color.name().to_uppercase();
                format!("{prefix}§{code}[{tag}] {name}")
            }
            None => format!("{prefix}§7{name}"),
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
) -> (Vec<Entity>, &'static str) {
    let Some(game) = player.match_id.and_then(|id| matches.get(id).ok()) else {
        let lobby = players.iter().filter(|(_, p)| p.match_id.is_none());
        return (lobby.map(|(entity, _)| entity).collect(), "");
    };
    let members = || players.iter_many(&game.roster);
    if !matches!(game.phase, Phase::Playing { .. }) {
        return (game.roster.clone(), "");
    }
    if player.life == Life::Eliminated {
        let watching = members().filter(|(_, p)| p.life == Life::Eliminated);
        return (
            watching.map(|(entity, _)| entity).collect(),
            "§7[SPECTATOR] ",
        );
    }
    if game.mode.team_size() == 1 {
        return (game.roster.clone(), "");
    }
    if shout {
        return (game.roster.clone(), "§6[SHOUT] ");
    }
    let team = members().filter(|(entity, p)| *entity == speaker || p.team == player.team);
    (team.map(|(entity, _)| entity).collect(), "§a[TEAM] ")
}

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn talk(
    server: Res<Server>,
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
        let text = format::clean(message, LENGTH);
        let Ok(mut guard) = guards.get_mut(speaker) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let mut tell = |player: Entity, line: String| {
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
                tell(speaker, "§cShouting is for players in a team match.".into());
                continue;
            }
            if tick < guard.shout_from {
                let wait = (guard.shout_from - tick + 19) / 20;
                tell(speaker, format!("§cWait {wait}s before you shout again."));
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
        if let Err(why) = guard.allow(&text, tick) {
            tell(speaker, why.into());
            continue;
        }
        if shout {
            guard.shout_from = tick + SHOUT_TICKS;
        }
        if let Some(partner) = partner {
            // Not for the log either.
            tell(speaker, format!("§dTo {}§7: §f{text}", names.full(partner)));
            tell(
                partner,
                format!("§dFrom {}§7: §f{text}", names.full(speaker)),
            );
            guard.partner = Some(partner);
            if let Ok(mut guard) = guards.get_mut(partner) {
                guard.partner = Some(speaker);
            }
            continue;
        }
        if let Some(party) = party.filter(|_| channel == Channel::Party) {
            // Not for the log: it is between them.
            let line = format!("§9Party §8> {}§7: §f{text}", names.full(speaker));
            for player in party.online() {
                tell(player, line.clone());
            }
            continue;
        }
        let (to, tag) = route(speaker, player, shout, &matches, &players);
        let line = format!("{tag}{}§7: §f{text}", names.full(speaker));
        tracing::info!(target: "chat", "{}", format::clean(&line, 200));
        for player in to {
            tell(player, line.clone());
        }
    }
}

/// Lines about who comes and goes.
fn comings(
    joined: Query<(Entity, &Username), Added<Player>>,
    quit: Query<(Entity, &Username, &Player), Added<Despawned>>,
    players: Query<(Entity, &Player), Without<Despawned>>,
    mut audience: Audience,
) {
    let lobby = || players.iter().filter(|(_, p)| p.match_id.is_none());
    for (newcomer, name) in &joined {
        let text = format!("§7{} §ejoined the lobby.", format::clean(&name.0, 16));
        for (other, _) in lobby().filter(|(other, _)| *other != newcomer) {
            audience.one(other, text.clone());
        }
    }
    for (_, name, player) in &quit {
        if player.match_id.is_none() {
            let text = format!("§7{} §eleft the server.", format::clean(&name.0, 16));
            for (other, _) in lobby() {
                audience.one(other, text.clone());
            }
        }
    }
}

/// Answers to commands, for players and the console.
fn replies(mut replies: EventReader<Reply>, mut audience: Audience) {
    for reply in replies.read() {
        match reply.to {
            Sender::Player(player) => {
                let mut text = Text::text(reply.text.clone());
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
    mut audience: Audience,
    names: Names,
) {
    let name = |player| {
        everyone
            .get(player)
            .map_or_else(|_| "Someone".into(), |n| format::clean(&n.0, 16))
    };
    for event in events.joined.read() {
        let text = format!(
            "§7{} §ehas joined (§b{}§e/§b{}§e)!",
            name(event.player),
            event.count,
            event.capacity
        );
        audience.all(event.id, &text);
    }
    for event in events.left.read() {
        let playing = audience.matches.get(event.id).is_ok_and(Match::playing);
        let what = if playing && gone.contains(event.player) {
            "disconnected."
        } else if playing {
            "left the match."
        } else {
            "has quit!"
        };
        let who = if playing {
            names.colored(event.player)
        } else {
            format!("§7{}", name(event.player))
        };
        audience.all(event.id, &format!("{who} §e{what}"));
    }
    for event in events.rejoined.read() {
        let who = names.colored(event.player);
        audience.all(event.id, &format!("{who} §eis back."));
    }
    for event in events.cancelled.read() {
        audience.all(event.id, "§cNot enough players. The start is cancelled.");
    }
    for event in events.started.read() {
        let text = format!("§eThe game starts in §c{} §eseconds!", event.seconds);
        audience.all(event.id, &text);
    }
}

/// Ways to die: alone, and with someone to blame. `{v}` died, `{k}` did it.
fn death_lines(cause: Cause, by: bool) -> &'static [&'static str] {
    match (cause, by) {
        (Cause::Melee, _) => &[
            "{v} §7was slain by {k}§7.",
            "{v} §7lost a duel with {k}§7.",
            "{v} §7was outplayed by {k}§7.",
            "{v} §7ran into {k}§7's sword.",
            "{v} §7was sent home by {k}§7.",
            "{v} §7could not out-click {k}§7.",
        ],
        (Cause::Void, true) => &[
            "{v} §7was knocked into the void by {k}§7.",
            "{v} §7was shown the edge by {k}§7.",
            "{v} §7was bridged off by {k}§7.",
            "{v} §7took {k}§7's advice to jump.",
            "{v} §7learned to fly, thanks to {k}§7.",
        ],
        (Cause::Void, false) => &[
            "{v} §7fell into the void.",
            "{v} §7missed a block.",
            "{v} §7walked off the edge.",
            "{v} §7went looking for the bottom.",
            "{v} §7forgot to hold sneak.",
        ],
        (Cause::Fall, true) => &[
            "{v} §7was knocked off a high place by {k}§7.",
            "{v} §7hit the ground thanks to {k}§7.",
            "{v} §7could not land after meeting {k}§7.",
        ],
        (Cause::Fall, false) => &[
            "{v} §7hit the ground too hard.",
            "{v} §7misjudged the height.",
            "{v} §7forgot the water bucket.",
        ],
        (Cause::Projectile, true) => &[
            "{v} §7was shot by {k}§7.",
            "{v} §7stood still for {k}§7's aim.",
            "{v} §7was picked off by {k}§7.",
            "{v} §7caught {k}§7's arrow.",
        ],
        (Cause::Projectile, false) => &["{v} §7was shot down.", "{v} §7met a stray arrow."],
        (Cause::Mob, true) => &[
            "{v} §7was hunted down by {k}§7's pet.",
            "{v} §7lost to {k}§7's little helper.",
        ],
        (Cause::Mob, false) => &["{v} §7was mauled.", "{v} §7made a fine snack."],
        (Cause::Explosion, true) => &[
            "{v} §7was blown up by {k}§7.",
            "{v} §7opened {k}§7's present.",
            "{v} §7was launched by {k}§7's fireball.",
        ],
        (Cause::Explosion, false) => &["{v} §7blew up.", "{v} §7stood too close to the TNT."],
        (Cause::Fire, true) => &[
            "{v} §7was burnt up by {k}§7.",
            "{v} §7could not take {k}§7's heat.",
        ],
        (Cause::Operator, _) => &[
            "{v} §7was struck down.",
            "{v} §7angered the gods.",
            "{v} §7is no longer needed.",
        ],
        (Cause::Fire, false) => &["{v} §7burned to a crisp.", "{v} §7played with fire."],
    }
}

/// The line about a death. `pick` chooses among the ways of saying it.
fn death_line(cause: Cause, victim: &str, killer: Option<&str>, pick: usize) -> String {
    let lines = death_lines(cause, killer.is_some());
    // Only the lines for a blame can name one.
    let line = match killer {
        None if cause == Cause::Melee => "{v} §7died.",
        _ => lines[pick % lines.len()],
    };
    line.replace("{v}", victim)
        .replace("{k}", killer.unwrap_or_default())
}

const BED_LINES: [&str; 6] = [
    "was destroyed by",
    "was smashed by",
    "was torn apart by",
    "was turned into firewood by",
    "was put to sleep by",
    "was mistaken for kindling by",
];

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
    for (index, event) in events.died.read().enumerate() {
        let victim = names.colored(event.victim);
        let dragon = struck.get(event.victim).is_ok_and(|s| tick - s.0 <= 40);
        let killer = event.killer.filter(|k| *k != event.victim);
        let killer = killer.map(|killer| names.colored(killer));
        let mut line = if dragon && killer.is_none() {
            format!("{victim} §7was roasted by a dragon.")
        } else {
            let pick = tick as usize + index + event.victim.index() as usize;
            death_line(event.cause, &victim, killer.as_deref(), pick)
        };
        if event.final_kill {
            line.push_str(" §b§lFINAL KILL!");
        }
        audience.all(event.id, &line);
    }
    for event in events.beds.read() {
        let Ok(game) = audience.matches.get(event.id) else {
            continue;
        };
        let color = game.base(event.team).color;
        let pick = (tick as usize + event.team) % BED_LINES.len();
        let line = format!(
            "\n§f§lBED DESTRUCTION > §r{} §7Bed {} {}§7!\n",
            format::team(color),
            BED_LINES[pick],
            names.colored(event.breaker)
        );
        audience.all(event.id, &line);
    }
    for event in events.out.read() {
        let Ok(game) = audience.matches.get(event.id) else {
            continue;
        };
        let line = format!(
            "\n§f§lTEAM ELIMINATED > §r{} Team §7has been eliminated!\n",
            format::team(game.base(event.team).color)
        );
        audience.all(event.id, &line);
    }
    for event in events.reached.read() {
        let text = match event.step {
            TimelineStep::DiamondTwo => "§bDiamond §egenerators have been upgraded to Tier §cII",
            TimelineStep::DiamondThree => "§bDiamond §egenerators have been upgraded to Tier §cIII",
            TimelineStep::EmeraldTwo => "§2Emerald §egenerators have been upgraded to Tier §cII",
            TimelineStep::EmeraldThree => "§2Emerald §egenerators have been upgraded to Tier §cIII",
            TimelineStep::BedsGone => "§c§lAll beds have been destroyed!",
            TimelineStep::SuddenDeath => "§c§lSUDDEN DEATH! §r§cThe dragons attack.",
            TimelineStep::TimeUp => "§c§lThe time is up.",
        };
        audience.all(event.id, text);
    }
    for event in events.ended.read() {
        let text = match (event.reason, event.winner) {
            (EndReason::TimeUp, _) => "Draw. Time expired.".to_owned(),
            (_, None) => "Draw. All teams were eliminated.".to_owned(),
            (_, Some(team)) => {
                let Ok(game) = audience.matches.get(event.id) else {
                    continue;
                };
                format!("Team {} wins!", game.base(team).name())
            }
        };
        let mut lines = vec![
            "§a▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬".to_owned(),
            format!("§f§l{text}"),
        ];
        if let Ok(log) = logs.get(event.id) {
            for ((tally, kills), place) in log.top_killers(3).into_iter().zip(["1st", "2nd", "3rd"])
            {
                let name = format::clean(&tally.name, 16);
                lines.push(format!("§e{place} Killer §7- {name} §7- §a{kills}"));
            }
        }
        lines.push("§a▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬▬".to_owned());
        for &(player, _) in &event.players {
            for line in &lines {
                audience.one(player, line.clone());
            }
        }
    }
}

fn shopping(
    mut bought: EventReader<Purchased>,
    mut upgraded: EventReader<UpgradeBought>,
    mut refused: EventReader<PurchaseRefused>,
    mut audience: Audience,
) {
    for event in refused.read() {
        let text = match &event.refusal {
            Refusal::Unknown => "§cThere is no such item.".to_owned(),
            Refusal::TooFar => "§cMove closer to a shopkeeper.".to_owned(),
            Refusal::CannotAfford(why) => why.clone(),
            Refusal::AlreadyOwned => "§cYour team already has that upgrade.".to_owned(),
            Refusal::NoRoom => "§cMake room in your inventory first.".to_owned(),
        };
        audience.one(event.player, text);
    }
    for event in bought.read() {
        audience.one(event.player, format!("§aYou purchased §6{}", event.name));
    }
    for event in upgraded.read() {
        audience.one(event.player, format!("§aYou purchased §6{}", event.name));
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
