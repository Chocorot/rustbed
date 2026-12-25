//! Joining a match: the open one of the mode, or a new one.

use std::sync::Arc;

use valence::prelude::*;

use super::commands::{self, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply};
use super::matches::{Maps, Match, MatchId};
use super::player::{self, Player, PlayerQuery};
use super::signals::{MatchCreated, PlayerJoinedMatch};
use super::GameSet;
use crate::arena::Mode;
use crate::config::Settings;

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QueueSystems;

/// A player asks to play. Without a map, any open match of the mode will do.
#[derive(Event, Clone, Debug)]
pub struct JoinQueue {
    pub player: Entity,
    pub mode: Mode,
    pub map: Option<String>,
}

#[derive(bevy_ecs::system::SystemParam)]
struct Worlds<'w> {
    server: Res<'w, Server>,
    dimensions: Res<'w, DimensionTypeRegistry>,
    biomes: Res<'w, BiomeRegistry>,
    maps: Res<'w, Maps>,
    settings: Res<'w, Settings>,
}

#[derive(bevy_ecs::system::SystemParam)]
struct Requests<'w, 's> {
    queued: EventReader<'w, 's, JoinQueue>,
    invoked: EventReader<'w, 's, CommandInvoked>,
}

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn handle(
    mut commands: Commands,
    worlds: Worlds,
    mut requests: Requests,
    mut matches: Query<(Entity, &mut Match), Without<Despawned>>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
    mut replies: EventWriter<Reply>,
    mut joined: EventWriter<PlayerJoinedMatch>,
    mut created: EventWriter<MatchCreated>,
    // How many matches of each mode were given a random map.
    mut turns: Local<[usize; 5]>,
) {
    let mut wanted: Vec<_> = requests.queued.read().cloned().collect();
    for command in requests.invoked.read().filter(|c| c.name == "play") {
        let Some(player) = command.sender.player() else {
            continue;
        };
        let mode = match command.args.as_slice() {
            [name] => Mode::ALL.into_iter().find(|mode| mode.command() == name),
            _ => None,
        };
        match mode {
            Some(mode) => wanted.push(JoinQueue {
                player,
                mode,
                map: None,
            }),
            None => {
                replies.send_batch(Mode::ALL.map(|mode| {
                    let line = format!("{}: /play {}", mode.name(), mode.command());
                    Reply::new(command.sender, line)
                }));
            }
        }
    }

    // Matches made now do not exist in the world until the end of this system.
    let mut fresh: Vec<(MatchId, Match)> = Vec::new();
    for request in wanted {
        let Ok(mut entry) = players.get_mut(request.player) else {
            continue;
        };
        let mut reply = |text: &str| {
            replies.send(Reply::to_player(request.player, text));
        };
        if entry.player.team.is_some() {
            reply("Use /lobby to leave your match first.");
            continue;
        }
        // Who asks for a map joins only a match that will keep it.
        let fits = |game: &Match| {
            game.mode == request.mode
                && request
                    .map
                    .as_ref()
                    .is_none_or(|name| game.locked && game.map.name == *name)
        };
        let current = entry.player.match_id;
        let here = current.is_some_and(|id| {
            matches.get(id).is_ok_and(|(_, game)| fits(game))
                || fresh.iter().any(|(new, game)| *new == id && fits(game))
        });
        if here {
            reply("You are already in this queue.");
            continue;
        }

        let existing = matches
            .iter()
            .find(|(_, game)| game.open() && fits(game))
            .map(|(id, _)| id)
            .or_else(|| {
                let new = fresh.iter().find(|(_, game)| game.open() && fits(game));
                new.map(|(id, _)| *id)
            });
        let id = match existing {
            Some(id) => id,
            None => {
                let map = match &request.map {
                    Some(name) => worlds.maps.find(&worlds.settings, request.mode, Some(name)),
                    // Maps take turns.
                    None => {
                        let fitting: Vec<_> = worlds
                            .maps
                            .fitting(&worlds.settings, request.mode)
                            .collect();
                        let turn = &mut turns[request.mode.index()];
                        let next = (!fitting.is_empty()).then(|| fitting[*turn % fitting.len()]);
                        *turn = turn.wrapping_add(1);
                        next.cloned()
                    }
                };
                let Some(map) = map else {
                    reply("There is no such map for this mode.");
                    continue;
                };
                let id = commands.spawn_empty().id();
                let mut game = Match::new(request.mode, map);
                game.locked = request.map.is_some();
                fresh.push((id, game));
                created.send(MatchCreated {
                    id,
                    mode: request.mode,
                });
                id
            }
        };
        let mut waiting = matches.get_mut(id).ok();
        let game: &mut Match = match &mut waiting {
            Some((_, game)) => game,
            None => {
                let new = fresh.iter_mut().find(|(new, _)| *new == id);
                &mut new.expect("just made").1
            }
        };
        if !game.roster.contains(&request.player) {
            game.roster.push(request.player);
        }
        joined.send(PlayerJoinedMatch {
            id,
            player: request.player,
            mode: game.mode,
            count: game.roster.len(),
            capacity: game.mode.capacity(),
        });
        player::enter_match(&mut entry, id, worlds.server.current_tick());
    }

    for (id, game) in fresh {
        let map = Arc::clone(&game.map);
        let layer = map.layer(&worlds.dimensions, &worlds.biomes, &worlds.server);
        commands.entity(id).insert((game, layer));
    }
}

/// What the player waits for, if anything.
#[allow(dead_code)] // For the lobby sidebar and the leave item.
pub fn queued(player: &Player) -> Option<MatchId> {
    player.match_id.filter(|_| player.team.is_none())
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<JoinQueue>()
        .add_command(CommandSpec {
            name: "play",
            usage: "/play <mode>",
            permission: Permission::Everyone,
            args: commands::Args::Choices(Mode::ALL.iter().map(|mode| mode.command()).collect()),
        })
        .add_systems(
            Update,
            // After `/lobby`, so that leaving and joining in one tick works.
            handle
                .in_set(QueueSystems)
                .in_set(GameSet::Act)
                .after(player::leave_command),
        );
}

#[cfg(test)]
mod tests;
