//! Coming from another mode and going back to it. What a guide of the main lobby
//! or another mode can say about a player it sends:
//!
//! | `data` | What happens |
//! | --- | --- |
//! | nothing | They arrive in the lobby |
//! | a mode, as in `/play solo` | They queue for it |
//! | `party`, from the loader | They join the match that their leader waits in |

use std::collections::HashSet;

use rustgate_sdk::gate::{self, Gate};
use rustgate_sdk::link::message::CALLED;
use rustgate_sdk::players::Arrival;
use valence::prelude::*;

use super::commands::{Reply, Sender};
use super::matches::Match;
use super::player::{Life, Player};
use super::queue::{JoinMatch, JoinQueue, QueueSystems};
use super::{GameSet, LookSet};
use crate::arena::Mode;
use crate::config::{Settings, TO_HUB};

/// What the loader was last told about where a player is.
#[derive(Component, Default, PartialEq)]
struct Told(String, String);

type Newcomer = (Entity, &'static UniqueId, &'static Arrival);

/// Does what those who arrive came for.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn welcome(
    mut commands: Commands,
    newcomers: Query<Newcomer, Added<Player>>,
    parties: Res<gate::Parties>,
    players: Query<(&UniqueId, &Player), Without<Despawned>>,
    matches: Query<&Match, Without<Despawned>>,
    mut queue: EventWriter<JoinQueue>,
    mut join: EventWriter<JoinMatch>,
    mut replies: EventWriter<Reply>,
) {
    for (player, uuid, arrival) in &newcomers {
        commands.entity(player).insert(Told::default());
        if arrival.data.is_empty() {
            continue;
        }
        if arrival.data == CALLED {
            let leader = parties.leader_of(uuid.0);
            let mut there = players.iter().filter(|(own, _)| Some(own.0) == leader);
            let id = there.next().and_then(|(_, leader)| leader.match_id);
            // If the leader queues only later, the queue takes them along.
            if let Some(id) = id.filter(|id| matches.get(*id).is_ok_and(Match::waiting)) {
                let players = vec![player];
                join.send(JoinMatch { players, id });
            }
            continue;
        }
        match Mode::find(&arrival.data) {
            Some(mode) => {
                let map = None;
                queue.send(JoinQueue { player, mode, map });
            }
            None => {
                let text = format!("There is no mode {}. Choose one here.", arrival.data);
                replies.send(Reply::error(Sender::Player(player), text));
            }
        }
    }
}

type Staying = (With<Arrival>, Without<Despawned>);

/// With `return_to = "hub"`, whoever leaves a match goes on to the main lobby.
fn return_to_hub(
    settings: Res<Settings>,
    gate: Res<Gate>,
    players: Query<(Entity, &UniqueId, &Player), Staying>,
    mut playing: Local<HashSet<Entity>>,
) {
    if settings.return_to != TO_HUB {
        playing.clear();
        return;
    }
    for (entity, uuid, player) in &players {
        if player.match_id.is_some() {
            playing.insert(entity);
        } else if playing.remove(&entity) {
            gate.send_to_hub(uuid.0);
        }
    }
    playing.retain(|player| players.contains(*player));
}

/// Tells the loader where players are, for their friends.
fn report(
    gate: Res<Gate>,
    matches: Query<&Match, Without<Despawned>>,
    mut players: Query<(&UniqueId, &Player, &mut Told), Without<Despawned>>,
) {
    for (uuid, player, mut told) in &mut players {
        let game = player.match_id.and_then(|id| matches.get(id).ok());
        let place = match game {
            None => "in the lobby".into(),
            Some(game) if game.waiting() => format!("waiting for {}", game.mode.name()),
            Some(game) if player.life == Life::Eliminated && player.team.is_none() => {
                format!("watching {}", game.mode.name())
            }
            Some(game) => format!("playing {}", game.mode.name()),
        };
        let room = match player.match_id {
            Some(id) => format!("rustbed {}", id.index()),
            None => "rustbed".into(),
        };
        let new = Told(place, room);
        if told.set_if_neq(new) {
            gate.place(uuid.0, told.0.clone(), told.1.clone());
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            welcome.in_set(GameSet::Act).before(QueueSystems),
            return_to_hub
                .in_set(GameSet::Lifecycle)
                .after(super::player::LifeSystems),
            report.in_set(LookSet::Count),
        ),
    );
}

#[cfg(test)]
mod tests;
