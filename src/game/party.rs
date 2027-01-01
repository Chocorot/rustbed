//! Parties, as matches see them: who comes along, and who shares a team. The
//! loader keeps the parties themselves and has the commands for them.

use rustgate_sdk::gate::{self, Called};
use valence::prelude::*;

use super::commands::{CommandInvoked, Reply, Sender};
use super::matches::Match;
use super::player::{Life, Player};
use super::queue::{JoinMatch, QueueSystems};
use super::GameSet;

type Here = (With<Client>, Without<Despawned>);

/// The parties of those who are in this mode.
#[derive(bevy_ecs::system::SystemParam)]
pub struct Parties<'w, 's> {
    all: Res<'w, gate::Parties>,
    people: Query<'w, 's, (Entity, &'static UniqueId, &'static Username), Here>,
}

/// A party, without the members who are somewhere else.
pub struct Party<'a> {
    leader: Option<Entity>,
    members: Vec<(Entity, &'a str)>,
}

impl Party<'_> {
    /// The members who are here, the leader first.
    pub fn online(&self) -> Vec<Entity> {
        self.members.iter().map(|(member, _)| *member).collect()
    }

    pub fn name(&self, player: Entity) -> &str {
        let found = self.members.iter().find(|(member, _)| *member == player);
        found.map_or("Someone", |(_, name)| name)
    }

    pub fn leads(&self, player: Entity) -> bool {
        self.leader == Some(player)
    }
}

impl Parties<'_, '_> {
    fn party(&self, player: Entity) -> Option<&rustgate_sdk::link::message::Party> {
        let (_, uuid, _) = self.people.get(player).ok()?;
        self.all.of(uuid.0)
    }

    pub fn of(&self, player: Entity) -> Option<Party<'_>> {
        let party = self.party(player)?;
        let find = |uuid: &Uuid| {
            let mut people = self.people.iter();
            let found = people.find(|(_, own, _)| own.0 == *uuid);
            found.map(|(entity, _, name)| (entity, name.0.as_str()))
        };
        let first = party.members.first().filter(|_| party.led);
        Some(Party {
            leader: first.and_then(find).map(|(leader, _)| leader),
            members: party.members.iter().filter_map(find).collect(),
        })
    }

    /// The team of each player of a match. A party shares one as far as it
    /// fits, and everyone else goes where the fewest are.
    pub fn teams(&self, roster: &[Entity], count: usize, size: usize) -> Vec<usize> {
        let mut groups: Vec<(Option<u64>, Vec<usize>)> = Vec::new();
        for (index, &player) in roster.iter().enumerate() {
            let party = self.party(player).map(|party| party.id);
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

/// `/p warp`: brings those who are free to the match of the leader, or back to
/// the lobby.
fn gather(
    mut called: EventReader<Called>,
    players: Query<&Player, Without<Despawned>>,
    matches: Query<&Match, Without<Despawned>>,
    mut join: EventWriter<JoinMatch>,
    mut lobby: EventWriter<CommandInvoked>,
    mut replies: EventWriter<Reply>,
) {
    for call in called.read() {
        let Ok(own) = players.get(call.leader) else {
            continue;
        };
        let to = own.match_id;
        let open = to.and_then(|id| matches.get(id).ok());
        if to.is_some() && !open.is_some_and(Match::waiting) {
            let text = "You cannot call your party into a match that goes on.";
            replies.send(Reply::error(Sender::Player(call.leader), text));
            continue;
        }
        // Nobody is pulled out of a match they are still in.
        let free = |player: &Entity| {
            players
                .get(*player)
                .is_ok_and(|p| p.match_id != to && (p.team.is_none() || p.life == Life::Eliminated))
        };
        let others: Vec<_> = call.players.iter().copied().filter(free).collect();
        if others.is_empty() {
            let text = "Nobody of your party can be called here.";
            replies.send(Reply::error(Sender::Player(call.leader), text));
            continue;
        }
        let text = format!("§eCalled §b{} §eof your party here.", others.len());
        match to {
            Some(id) => {
                let players = others;
                join.send(JoinMatch { players, id });
            }
            None => {
                let leave = |player| CommandInvoked {
                    sender: Sender::Player(player),
                    name: "lobby",
                    args: Vec::new(),
                };
                lobby.send_batch(others.into_iter().map(leave));
            }
        }
        replies.send(Reply::to_player(call.leader, text));
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        gather
            .in_set(GameSet::Act)
            .before(QueueSystems)
            .before(super::player::leave_command),
    );
}

#[cfg(test)]
mod tests;
