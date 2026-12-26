//! Parties: friends who queue together and play in one team as far as it fits.
//! The queue asks `Parties` who comes along, `matches` who shares a team, and
//! `chat` who hears a party message.

use valence::prelude::*;

use super::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply, Sender,
};
use super::matches::Match;
use super::player::{Life, Player};
use super::queue::JoinMatch;
use super::timer::Timer;
use super::GameSet;

/// How long an invite can be accepted.
const INVITE_TICKS: i64 = 60 * 20;
/// How long the place of a member who disconnected is kept.
const AWAY_TICKS: i64 = 5 * 60 * 20;
/// The players of the largest match.
const MOST: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    Member,
    Moderator,
    Leader,
}

#[derive(Debug)]
pub struct Member {
    uuid: Uuid,
    name: String,
    rank: Rank,
    /// The player, or until when their place is kept.
    here: Result<Entity, Timer>,
}

#[derive(Debug)]
pub struct Party {
    id: u64,
    members: Vec<Member>,
}

impl Party {
    /// The members who are connected, the leader first.
    pub fn online(&self) -> Vec<Entity> {
        let mut all: Vec<_> = self.members.iter().collect();
        all.sort_by_key(|member| std::cmp::Reverse(member.rank));
        all.iter().filter_map(|member| member.here.ok()).collect()
    }

    fn member(&self, player: Entity) -> Option<&Member> {
        let mut members = self.members.iter();
        members.find(|member| member.here == Ok(player))
    }

    fn named(&self, name: &str) -> Option<&Member> {
        let mut members = self.members.iter();
        members.find(|member| member.name.eq_ignore_ascii_case(name))
    }

    pub fn name(&self, player: Entity) -> &str {
        self.member(player).map_or("Someone", |member| &member.name)
    }

    pub fn leads(&self, player: Entity) -> bool {
        self.member(player).is_some_and(|m| m.rank == Rank::Leader)
    }

    fn set_rank(&mut self, uuid: Uuid, rank: Rank) {
        for member in self.members.iter_mut().filter(|m| m.uuid == uuid) {
            member.rank = rank;
        }
    }

    /// Takes a member out. Whoever ranks highest, and is here, leads next.
    fn remove(&mut self, uuid: Uuid) -> Option<&Member> {
        self.members.retain(|member| member.uuid != uuid);
        if self.members.iter().any(|m| m.rank == Rank::Leader) {
            return None;
        }
        // Of equals the last is the largest, so they are looked at backwards.
        let members = self.members.iter_mut().rev();
        let next = members.max_by_key(|member| (member.here.is_ok(), member.rank))?;
        next.rank = Rank::Leader;
        Some(next)
    }

    fn tell(&self, replies: &mut EventWriter<Reply>, text: &str) {
        replies.send_batch(self.online().into_iter().map(|p| Reply::to_player(p, text)));
    }
}

#[derive(Debug)]
struct Invite {
    party: u64,
    from: String,
    to: Uuid,
    name: String,
    until: Timer,
    /// It is kept until its time is up all the same, so that nobody is asked
    /// again and again.
    denied: bool,
}

#[derive(Resource, Default)]
pub struct Parties {
    all: Vec<Party>,
    invites: Vec<Invite>,
    made: u64,
}

impl Parties {
    pub fn of(&self, player: Entity) -> Option<&Party> {
        self.all.iter().find(|party| party.member(player).is_some())
    }

    fn index(&self, player: Entity) -> Option<usize> {
        let mut all = self.all.iter();
        all.position(|party| party.member(player).is_some())
    }

    /// Ends the parties in which one is alone and nobody else is asked.
    fn end_empty(&mut self, replies: &mut EventWriter<Reply>) {
        let invites = &self.invites;
        self.all.retain(|party| {
            let asked = invites.iter().any(|i| i.party == party.id && !i.denied);
            let goes_on = party.members.len() > 1 || (asked && !party.online().is_empty());
            if !goes_on {
                party.tell(replies, "§eThe party ended, as nobody else is in it.");
            }
            goes_on
        });
        let all = &self.all;
        self.invites
            .retain(|invite| all.iter().any(|party| party.id == invite.party));
    }

    /// The team of each player of a match. A party shares one as far as it
    /// fits, and everyone else goes where the fewest are.
    pub fn teams(&self, roster: &[Entity], count: usize, size: usize) -> Vec<usize> {
        let mut groups: Vec<(Option<u64>, Vec<usize>)> = Vec::new();
        for (index, &player) in roster.iter().enumerate() {
            let party = self.of(player).map(|party| party.id);
            let open = groups
                .iter_mut()
                .find(|(id, group)| party.is_some() && *id == party && group.len() < size);
            match open {
                Some((_, group)) => group.push(index),
                None => groups.push((party, vec![index])),
            }
        }
        // The largest first, while there is room for them.
        groups.sort_by_key(|(_, group)| std::cmp::Reverse(group.len()));
        let mut filled = vec![0; count];
        let mut teams = vec![0; roster.len()];
        for (_, group) in groups {
            let emptiest = |filled: &[usize]| (0..count).min_by_key(|&team| filled[team]);
            let together = emptiest(&filled).filter(|&team| filled[team] + group.len() <= size);
            for index in group {
                let team = together.or_else(|| emptiest(&filled)).unwrap_or(0);
                filled[team] += 1;
                teams[index] = team;
            }
        }
        teams
    }
}

/// Those who are connected.
#[derive(bevy_ecs::system::SystemParam)]
struct People<'w, 's> {
    all: Query<
        'w,
        's,
        (
            Entity,
            &'static Username,
            &'static UniqueId,
            &'static Player,
        ),
        Without<Despawned>,
    >,
    matches: Query<'w, 's, &'static Match, Without<Despawned>>,
}

impl People<'_, '_> {
    fn named(&self, name: &str) -> Option<(Entity, &str, Uuid)> {
        let mut all = self.all.iter();
        let found = all.find(|(_, other, ..)| other.0.eq_ignore_ascii_case(name));
        found.map(|(entity, name, uuid, _)| (entity, name.0.as_str(), uuid.0))
    }
}

/// Follows who disconnects and comes back, and ends what has run out.
fn watch(
    server: Res<Server>,
    people: People,
    mut parties: ResMut<Parties>,
    mut replies: EventWriter<Reply>,
) {
    if parties.all.is_empty() {
        return;
    }
    let tick = server.current_tick();
    let parties = &mut *parties;
    for party in &mut parties.all {
        let mut news = Vec::new();
        let mut gone = Vec::new();
        for member in &mut party.members {
            let name = &member.name;
            match member.here {
                Ok(entity) if !people.all.contains(entity) => {
                    member.here = Err(Timer::after(tick, AWAY_TICKS));
                    let minutes = AWAY_TICKS / 1200;
                    news.push(format!(
                        "§7{name} §edisconnected. Their place is kept for §c{minutes} §eminutes."
                    ));
                }
                Ok(_) => {}
                Err(until) => {
                    let back = people.all.iter().find(|found| found.2 .0 == member.uuid);
                    if let Some((entity, ..)) = back {
                        member.here = Ok(entity);
                        news.push(format!("§7{name} §eis back in the party."));
                    } else if until.done(tick) {
                        news.push(format!("§7{name} §ewas away too long and left the party."));
                        gone.push(member.uuid);
                    }
                }
            }
        }
        for uuid in gone {
            if let Some(next) = party.remove(uuid) {
                news.push(format!("§7{} §enow leads the party.", next.name));
            }
        }
        for text in news {
            party.tell(&mut replies, &text);
        }
    }
    let all = &parties.all;
    parties.invites.retain(|invite| {
        let over = invite.until.done(tick);
        if over && !invite.denied {
            if let Some(party) = all.iter().find(|party| party.id == invite.party) {
                let text = format!("§eThe invite to §7{} §ehas run out.", invite.name);
                party.tell(&mut replies, &text);
            }
        }
        !over
    });
    parties.end_empty(&mut replies);
}

/// One command of a player who is connected.
struct Asker<'a> {
    player: Entity,
    name: &'a str,
    uuid: Uuid,
    tick: i64,
}

/// What a command answers in red when it does not work.
type Answer = Result<(), String>;

impl Parties {
    /// The party of someone who may do what they ask.
    fn led(&self, asker: &Asker, needed: Rank) -> Result<usize, String> {
        let index = self.index(asker.player).ok_or("You are not in a party.")?;
        let own = self.all[index].member(asker.player).map(|m| m.rank);
        if own < Some(needed) {
            return Err(match needed {
                Rank::Leader => "Only the party leader can do that.",
                _ => "Only the party leader and moderators can do that.",
            }
            .into());
        }
        Ok(index)
    }

    /// Another member, by name.
    fn other(&self, index: usize, asker: &Asker, name: &str) -> Result<(Uuid, String), String> {
        let shown = super::format::clean(name, 16);
        let member = self.all[index]
            .named(name)
            .ok_or_else(|| format!("{shown} is not in your party."))?;
        if member.uuid == asker.uuid {
            return Err("That is you.".into());
        }
        Ok((member.uuid, member.name.clone()))
    }

    fn invite(
        &mut self,
        asker: &Asker,
        name: &str,
        people: &People,
        replies: &mut EventWriter<Reply>,
    ) -> Answer {
        let shown = super::format::clean(name, 16);
        let found = people.named(name);
        let (target, name, uuid) = found.ok_or_else(|| format!("{shown} is not online."))?;
        if target == asker.player {
            return Err("You cannot invite yourself.".into());
        }
        let index = match self.index(asker.player) {
            Some(_) => self.led(asker, Rank::Moderator)?,
            None => {
                self.made += 1;
                self.all.push(Party {
                    id: self.made,
                    members: vec![Member {
                        uuid: asker.uuid,
                        name: asker.name.to_owned(),
                        rank: Rank::Leader,
                        here: Ok(asker.player),
                    }],
                });
                self.all.len() - 1
            }
        };
        let party = &self.all[index];
        if party.member(target).is_some() {
            return Err(format!("{name} is already in your party."));
        }
        let mut invites = self.invites.iter();
        if invites.any(|invite| invite.party == party.id && invite.to == uuid) {
            return Err(format!("{name} was invited a moment ago."));
        }
        let asked = self.invites.iter().filter(|i| i.party == party.id).count();
        if party.members.len() + asked >= MOST {
            return Err(format!("A party has at most {MOST} players."));
        }
        self.invites.push(Invite {
            party: party.id,
            from: asker.name.to_owned(),
            to: uuid,
            name: name.to_owned(),
            until: Timer::after(asker.tick, INVITE_TICKS),
            denied: false,
        });
        let seconds = INVITE_TICKS / 20;
        party.tell(
            replies,
            &format!(
                "§7{} §einvited §7{name} §eto the party. They have §c{seconds} §eseconds to accept.",
                asker.name
            ),
        );
        let text = format!(
            "§7{} §einvites you to their party! You have §c{seconds} §eseconds.",
            asker.name
        );
        let reply = Reply::to_player(target, text)
            .button("§a§l[ACCEPT]", format!("/party accept {}", asker.name))
            .button("§c§l[DENY]", format!("/party deny {}", asker.name));
        replies.send(reply);
        Ok(())
    }

    /// The newest open invite of a player, from someone or from anyone.
    fn invited(&self, asker: &Asker, from: Option<&str>) -> Result<usize, String> {
        let mut invites = self.invites.iter();
        let found = invites.rposition(|invite| {
            let named = from.is_none_or(|from| {
                let party = self.all.iter().find(|party| party.id == invite.party);
                invite.from.eq_ignore_ascii_case(from)
                    || party.is_some_and(|party| party.named(from).is_some())
            });
            invite.to == asker.uuid && !invite.denied && named
        });
        found.ok_or_else(|| "There is no such party invite.".into())
    }

    fn accept(
        &mut self,
        asker: &Asker,
        from: Option<&str>,
        replies: &mut EventWriter<Reply>,
    ) -> Answer {
        let invite = self.invited(asker, from)?;
        if self.index(asker.player).is_some() {
            return Err("Leave your party first: /party leave.".into());
        }
        let id = self.invites.remove(invite).party;
        let party = self.all.iter_mut().find(|party| party.id == id);
        let party = party.ok_or("That party has ended.")?;
        party.members.push(Member {
            uuid: asker.uuid,
            name: asker.name.to_owned(),
            rank: Rank::Member,
            here: Ok(asker.player),
        });
        party.tell(replies, &format!("§7{} §ejoined the party.", asker.name));
        Ok(())
    }

    fn deny(
        &mut self,
        asker: &Asker,
        from: Option<&str>,
        replies: &mut EventWriter<Reply>,
    ) -> Answer {
        let index = self.invited(asker, from)?;
        let invite = &mut self.invites[index];
        invite.denied = true;
        let text = format!("§eYou denied the invite of §7{}§e.", invite.from);
        replies.send(Reply::to_player(asker.player, text));
        if let Some(party) = self.all.iter().find(|party| party.id == invite.party) {
            party.tell(replies, &format!("§7{} §cdenied the invite.", asker.name));
        }
        Ok(())
    }

    fn leave(&mut self, asker: &Asker, replies: &mut EventWriter<Reply>) -> Answer {
        let index = self.led(asker, Rank::Member)?;
        let party = &mut self.all[index];
        let next = party.remove(asker.uuid).map(|next| next.name.clone());
        replies.send(Reply::to_player(asker.player, "§eYou left the party."));
        party.tell(replies, &format!("§7{} §eleft the party.", asker.name));
        if let Some(next) = next {
            party.tell(replies, &format!("§7{next} §enow leads the party."));
        }
        Ok(())
    }

    fn kick(&mut self, asker: &Asker, name: &str, replies: &mut EventWriter<Reply>) -> Answer {
        let index = self.led(asker, Rank::Moderator)?;
        let (uuid, name) = self.other(index, asker, name)?;
        let party = &mut self.all[index];
        let rank = |uuid| {
            let mut members = party.members.iter();
            members.find(|m| m.uuid == uuid).map(|m| m.rank)
        };
        if rank(uuid) >= rank(asker.uuid) {
            return Err(format!("You cannot kick {name}."));
        }
        party.tell(replies, &format!("§7{name} §ewas kicked from the party."));
        party.remove(uuid);
        Ok(())
    }

    fn promote(
        &mut self,
        asker: &Asker,
        name: &str,
        lead: bool,
        replies: &mut EventWriter<Reply>,
    ) -> Answer {
        let index = self.led(asker, Rank::Leader)?;
        let (uuid, name) = self.other(index, asker, name)?;
        let party = &mut self.all[index];
        let member = party.members.iter().find(|m| m.uuid == uuid);
        if lead {
            if member.is_some_and(|member| member.here.is_err()) {
                return Err(format!("{name} is not online."));
            }
            party.set_rank(asker.uuid, Rank::Moderator);
            party.set_rank(uuid, Rank::Leader);
            party.tell(replies, &format!("§7{name} §enow leads the party."));
            return Ok(());
        }
        if member.is_some_and(|member| member.rank == Rank::Moderator) {
            return Err(format!(
                "{name} is a moderator already. /party transfer makes them the leader."
            ));
        }
        party.set_rank(uuid, Rank::Moderator);
        party.tell(replies, &format!("§7{name} §eis now a party moderator."));
        Ok(())
    }

    fn list(&self, asker: &Asker, replies: &mut EventWriter<Reply>) -> Answer {
        let party = &self.all[self.led(asker, Rank::Member)?];
        let mut lines = vec![format!("§6Party ({})", party.members.len())];
        for (rank, title) in [
            (Rank::Leader, "Leader"),
            (Rank::Moderator, "Moderators"),
            (Rank::Member, "Members"),
        ] {
            let members = party.members.iter().filter(|member| member.rank == rank);
            let names: Vec<_> = members
                .map(|member| {
                    let dot = if member.here.is_ok() { "§a" } else { "§c" };
                    format!("§7{} {dot}●", member.name)
                })
                .collect();
            if !names.is_empty() {
                lines.push(format!("§e{title}: {}", names.join(" ")));
            }
        }
        for line in lines {
            replies.send(Reply::to_player(asker.player, line));
        }
        Ok(())
    }

    fn disband(&mut self, asker: &Asker, replies: &mut EventWriter<Reply>) -> Answer {
        let index = self.led(asker, Rank::Leader)?;
        let party = self.all.remove(index);
        party.tell(replies, &format!("§7{} §edisbanded the party.", asker.name));
        Ok(())
    }
}

/// Where the others go when the leader calls them.
#[derive(bevy_ecs::system::SystemParam)]
struct Calls<'w> {
    lobby: EventWriter<'w, CommandInvoked>,
    join: EventWriter<'w, JoinMatch>,
}

impl Calls<'_> {
    fn warp(
        &mut self,
        parties: &Parties,
        asker: &Asker,
        people: &People,
        replies: &mut EventWriter<Reply>,
    ) -> Answer {
        let party = &parties.all[parties.led(asker, Rank::Leader)?];
        let state = |player| people.all.get(player).ok().map(|found| found.3);
        let own = state(asker.player).ok_or("You are not here.")?;
        let to = own.match_id;
        let open = to.and_then(|id| people.matches.get(id).ok());
        if to.is_some() && !open.is_some_and(Match::waiting) {
            return Err("You cannot call your party into a match that goes on.".into());
        }
        // Nobody is pulled out of a match they are still in.
        let free = |player: &Entity| {
            state(*player).is_some_and(|p| {
                p.match_id != to && (p.team.is_none() || p.life == Life::Eliminated)
            })
        };
        let others: Vec<_> = party.online().into_iter().filter(free).collect();
        if others.is_empty() {
            return Err("Nobody of your party can be called here.".into());
        }
        let text = format!("§eCalled §b{} §eof your party here.", others.len());
        match to {
            Some(id) => {
                self.join.send(JoinMatch {
                    players: others,
                    id,
                });
            }
            None => {
                let leave = |player| CommandInvoked {
                    sender: Sender::Player(player),
                    name: "lobby",
                    args: Vec::new(),
                };
                self.lobby.send_batch(others.into_iter().map(leave));
            }
        }
        replies.send(Reply::to_player(asker.player, text));
        Ok(())
    }
}

fn run(
    server: Res<Server>,
    mut set: ParamSet<(EventReader<CommandInvoked>, Calls)>,
    people: People,
    mut parties: ResMut<Parties>,
    mut replies: EventWriter<Reply>,
) {
    let mut reader = set.p0();
    let invoked = reader.read().filter(|command| command.name == "party");
    let invoked: Vec<_> = invoked.cloned().collect();
    for command in invoked {
        let player = command.sender.player();
        let Some((player, name, uuid, _)) = player.and_then(|p| people.all.get(p).ok()) else {
            continue;
        };
        let asker = Asker {
            player,
            name: &name.0,
            uuid: uuid.0,
            tick: server.current_tick(),
        };
        let word = command.args.first().map_or("", String::as_str);
        let other = command.args.get(1).map(String::as_str);
        let name = other.unwrap_or_default();
        let out = &mut replies;
        let answer = match word {
            "invite" => parties.invite(&asker, name, &people, out),
            "accept" => parties.accept(&asker, other, out),
            "deny" => parties.deny(&asker, other, out),
            "leave" => parties.leave(&asker, out),
            "kick" => parties.kick(&asker, name, out),
            "promote" => parties.promote(&asker, name, false, out),
            "transfer" => parties.promote(&asker, name, true, out),
            "list" => parties.list(&asker, out),
            "disband" => parties.disband(&asker, out),
            "warp" => set.p1().warp(&parties, &asker, &people, out),
            "chat" => Ok(()), // `chat` passes it on.
            name => parties.invite(&asker, name, &people, out),
        };
        if let Err(why) = answer {
            replies.send(Reply::error(command.sender, why));
        }
        parties.end_empty(&mut replies);
    }
}

pub(super) fn plugin(app: &mut App) {
    let words = vec![
        ("invite", Args::Player),
        ("accept", Args::MaybePlayer),
        ("deny", Args::MaybePlayer),
        ("list", Args::Nothing),
        ("leave", Args::Nothing),
        ("chat", Args::Text("message")),
        ("warp", Args::Nothing),
        ("kick", Args::Player),
        ("promote", Args::Player),
        ("transfer", Args::Player),
        ("disband", Args::Nothing),
    ];
    let args = Args::Words(words, Some(Box::new(Args::Player)));
    let spec = CommandSpec::new("party", Permission::Player, args);
    app.init_resource::<Parties>()
        .add_command(spec.aliases(&[("p", ""), ("pl", "list"), ("pc", "chat")]))
        .add_systems(
            Update,
            (watch, run)
                .chain()
                .in_set(GameSet::Act)
                .before(super::queue::QueueSystems)
                .before(super::player::leave_command),
        );
}

#[cfg(test)]
mod tests;
