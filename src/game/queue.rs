//! Joining a match: the open one of the mode, or a new one.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use valence::prelude::*;

use super::commands::{
    Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply, Sender,
};
use super::matches::{Foes, Maps, Match, MatchId};
use super::party::Parties;
use super::player::{self, Life, PlayerQuery};
use super::signals::{MatchCreated, PlayerJoinedMatch};
use super::{GameSet, Layers};
use crate::arena::Mode;
use crate::config::{Settings, Store};

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QueueSystems;

/// A player asks to play. Without a map, any open match of the mode will do.
#[derive(Event, Clone, Debug)]
pub struct JoinQueue {
    pub player: Entity,
    pub mode: Mode,
    pub map: Option<String>,
}

/// A player asks for a match of their own against bots, or of bots only.
#[derive(Event, Clone, Debug)]
pub struct PlayBots {
    pub join: JoinQueue,
    pub foes: Foes,
}

/// Brings players who are not in a match to one that waits.
#[derive(Event, Clone, Debug)]
pub struct JoinMatch {
    pub players: Vec<Entity>,
    pub id: MatchId,
}

/// Gives a player a place in a match.
fn add(game: &mut Match, id: MatchId, player: Entity) -> PlayerJoinedMatch {
    if !game.roster.contains(&player) {
        game.roster.push(player);
    }
    PlayerJoinedMatch {
        id,
        player,
        mode: game.mode,
        count: game.roster.len(),
        capacity: game.mode.capacity(),
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Worlds<'w, 's> {
    server: Res<'w, Server>,
    dimensions: Res<'w, DimensionTypeRegistry>,
    biomes: Res<'w, BiomeRegistry>,
    maps: Res<'w, Maps>,
    settings: Res<'w, Settings>,
    layers: Res<'w, Layers>,
    parties: Parties<'w, 's>,
    store: Res<'w, Store>,
}

#[derive(bevy_ecs::system::SystemParam)]
struct Requests<'w, 's> {
    queued: EventReader<'w, 's, JoinQueue>,
    bots: EventReader<'w, 's, PlayBots>,
    invoked: EventReader<'w, 's, CommandInvoked>,
    called: EventReader<'w, 's, JoinMatch>,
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
    mut turns: Local<HashMap<&'static str, usize>>,
) {
    let mut wanted: Vec<_> = requests.queued.read().map(|r| (r.clone(), None)).collect();
    wanted.extend(requests.bots.read().map(|r| (r.join.clone(), Some(r.foes))));
    for command in requests.invoked.read().filter(|c| c.name == "play") {
        let Some(player) = command.sender.player() else {
            continue;
        };
        if let Some(mode) = command.args.first().and_then(|word| Mode::find(word)) {
            let map = None;
            wanted.push((JoinQueue { player, mode, map }, None));
        }
    }
    let tick = worlds.server.current_tick();

    for JoinMatch {
        players: called,
        id,
    } in requests.called.read()
    {
        let Ok((_, mut game)) = matches.get_mut(*id) else {
            continue;
        };
        for &player in called {
            if !game.open() {
                let text = "There is no room in the match of your party.";
                replies.send(Reply::error(Sender::Player(player), text));
            } else if let Ok(mut entry) = players.get_mut(player) {
                let lobby = worlds.layers.lobby;
                player::return_to_lobby(&mut commands, player, &mut entry, lobby, tick);
                joined.send(add(&mut game, *id, player));
                player::enter_match(&mut entry, *id, tick);
            }
        }
    }

    // Matches made now do not exist in the world until the end of this system.
    let mut fresh: Vec<(MatchId, Match)> = Vec::new();
    for (request, foes) in wanted {
        let Ok(entry) = players.get(request.player) else {
            continue;
        };
        let mut reply = |text: &str| {
            replies.send(Reply::error(Sender::Player(request.player), text));
        };
        if entry.player.team.is_some() {
            reply("Use /lobby to leave your match first.");
            continue;
        }
        let current = entry.player.match_id;
        let mut group = vec![request.player];
        // Who only watches needs no place, and no party.
        let watched = foes.is_some_and(|foes| foes.watched);
        let party = worlds.parties.of(request.player).filter(|_| !watched);
        if let Some(party) = &party {
            if !party.leads(request.player) {
                reply("Only the party leader can start a game. /party leave to play alone.");
                continue;
            }
            for member in party.online().into_iter().skip(1) {
                let Ok(other) = players.get(member) else {
                    continue;
                };
                // Who is out only watches, so they can come along.
                if other.player.team.is_none() || other.player.life == Life::Eliminated {
                    group.push(member);
                } else {
                    let name = party.name(member);
                    reply(&format!(
                        "{name} is still in a match and does not come along."
                    ));
                }
            }
            let most = request.mode.capacity();
            if group.len() > most {
                let (count, mode) = (group.len(), request.mode.name());
                reply(&format!(
                    "Your party has {count} players, but {mode} is for {most} at most."
                ));
                continue;
            }
            if foes.is_some() && group.len() == most {
                let mode = request.mode.name();
                reply(&format!(
                    "Your party fills all {most} places of {mode}, which leaves none for bots."
                ));
                continue;
            }
        }
        // Who asks for a map joins only a match that will keep it.
        let fits = |game: &Match| {
            game.mode == request.mode
                && game.foes.is_none()
                && request
                    .map
                    .as_ref()
                    .is_none_or(|name| game.map.name == *name)
        };
        let whole = |game: &Match| group.iter().all(|player| game.roster.contains(player));
        let here = foes.is_none()
            && current.is_some_and(|id| {
                let old = matches.get(id).is_ok_and(|(_, g)| fits(g) && whole(g));
                old || fresh
                    .iter()
                    .any(|(new, g)| *new == id && fits(g) && whole(g))
            });
        if here {
            reply("You are already in this queue.");
            continue;
        }
        let fits = |game: &Match| {
            let more = group.iter().filter(|p| !game.roster.contains(p)).count();
            fits(game) && game.waiting() && game.roster.len() + more <= game.mode.capacity()
        };

        let existing = matches
            .iter()
            .find(|(_, game)| foes.is_none() && fits(game))
            .map(|(id, _)| id)
            .or_else(|| {
                let mut fresh = fresh.iter();
                let new = fresh.find(|(_, game)| foes.is_none() && fits(game));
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
                        let turn = turns.entry(request.mode.short()).or_default();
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
                let mut game = Match::new(request.mode, map, worlds.store.0.clone());
                game.unranked = foes.is_some();
                game.foes = foes.map(|foes| Foes {
                    count: foes.count.min(if watched {
                        request.mode.capacity()
                    } else {
                        request.mode.capacity() - group.len()
                    }),
                    ..foes
                });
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
        for player in group {
            let Ok(mut entry) = players.get_mut(player) else {
                continue;
            };
            if watched {
                game.watchers.push(player);
                player::watch(&mut commands, player, &mut entry, id, tick);
                continue;
            }
            if entry.player.match_id == Some(id) {
                continue;
            }
            if entry.player.team.is_some() || entry.player.watching() {
                let lobby = worlds.layers.lobby;
                player::return_to_lobby(&mut commands, player, &mut entry, lobby, tick);
            }
            joined.send(add(game, id, player));
            player::enter_match(&mut entry, id, tick);
        }
    }

    for (id, game) in fresh {
        let map = Arc::clone(&game.map);
        let layer = map.layer(&worlds.dimensions, &worlds.biomes, &worlds.server);
        commands.entity(id).insert((game, layer));
    }
}

/// "solo|doubles|3s", as the help shows it.
fn mode_usage() -> &'static str {
    static USAGE: OnceLock<String> = OnceLock::new();
    USAGE.get_or_init(|| {
        let modes: Vec<_> = Mode::all().iter().map(|mode| mode.short()).collect();
        modes.join("|")
    })
}

pub(super) fn plugin(app: &mut App) {
    // Names may have spaces, which one word cannot.
    let mut words: Vec<&str> = Vec::new();
    let modes = Mode::all().iter();
    let short = modes.clone().map(|mode| mode.short());
    for word in short.chain(modes.flat_map(|mode| mode.words())) {
        if !word.contains(' ') && !words.iter().any(|w| w.eq_ignore_ascii_case(word)) {
            words.push(word);
        }
    }
    app.add_event::<JoinQueue>()
        .add_event::<JoinMatch>()
        .add_event::<PlayBots>()
        .add_command(CommandSpec::new(
            "play",
            Permission::Player,
            Args::OneOf(mode_usage(), words),
        ))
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
