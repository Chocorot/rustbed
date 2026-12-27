//! The world of the lobby, and changing it for another while people play.

use valence::prelude::*;

use super::matches::MatchScoped;
use super::player::{self, PlayerQuery};
use super::timer::Timer;
use super::{GameSet, Layers};
use crate::maps::Lobby;
use crate::net::Pace;

/// How long the old world stays, until every client is in the new one.
const LEAVING_TICKS: i64 = 20;

/// Takes this lobby in place of the present one. Everyone in the old one goes
/// along; matches go on.
#[derive(Event)]
pub struct NewLobby(pub Lobby);

/// A lobby that nobody is in any more.
#[derive(Component)]
struct Former(Timer);

/// `scenery` adds what stands in it after this.
pub fn setup(
    mut commands: Commands,
    lobby: Res<Lobby>,
    server: Res<Server>,
    dimensions: Res<DimensionTypeRegistry>,
    biomes: Res<BiomeRegistry>,
) {
    let lobby = commands
        .spawn(lobby.layer(&dimensions, &biomes, &server))
        .id();
    commands.insert_resource(Layers { lobby });
}

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn replace(
    mut commands: Commands,
    mut wanted: EventReader<NewLobby>,
    mut lobby: ResMut<Lobby>,
    mut layers: ResMut<Layers>,
    server: Res<Server>,
    dimensions: Res<DimensionTypeRegistry>,
    biomes: Res<BiomeRegistry>,
    mut players: Query<(Entity, PlayerQuery), Without<Despawned>>,
) {
    let Some(NewLobby(new)) = wanted.read().last() else {
        return;
    };
    let tick = server.current_tick();
    let old = layers.lobby;
    *lobby = new.clone();
    layers.lobby = commands
        .spawn(new.layer(&dimensions, &biomes, &server))
        .id();
    for (entity, mut entry) in &mut players {
        if entry.chunks.0 == old {
            player::return_to_lobby(&mut commands, entity, &mut entry, layers.lobby, tick);
        }
    }
    let gone = Former(Timer::after(tick, LEAVING_TICKS));
    commands.entity(old).insert(gone);
}

type NotPlayers = (Without<Client>, Without<Despawned>);

/// Removes a former lobby with everything in it, as a match goes.
fn clear(
    mut commands: Commands,
    server: Res<Server>,
    former: Query<(Entity, &Former), Without<Despawned>>,
    contents: Query<(Entity, &EntityLayerId), NotPlayers>,
    scoped: Query<(Entity, &MatchScoped), Without<Despawned>>,
) {
    for (world, former) in &former {
        if !former.0.done(server.current_tick()) {
            continue;
        }
        let inside = contents.iter().filter(|(_, layer)| layer.0 == world);
        let owned = scoped.iter().filter(|(_, owner)| owner.0 == world);
        let all = inside.map(|(entity, _)| entity);
        for entity in all.chain(owned.map(|(entity, _)| entity)).chain([world]) {
            commands.entity(entity).insert(Despawned);
        }
    }
}

/// In a lobby with so many players, a move is heard and shown each so many ticks.
/// Clients draw a move over three ticks, so up to three it looks the same.
fn pace(crowd: usize) -> u8 {
    match crowd {
        0..=30 => 1,
        31..=150 => 3,
        151..=400 => 4,
        _ => 6,
    }
}

/// Everyone in a world is told of each move in it, so a crowd moves less often.
/// Matches are always heard in full.
fn thin_moves(layers: Res<Layers>, clients: Query<(&VisibleChunkLayer, &Pace)>) {
    let inside = |world: &VisibleChunkLayer| world.0 == layers.lobby;
    let crowd = pace(clients.iter().filter(|(world, _)| inside(world)).count());
    for (world, pace) in &clients {
        pace.set(if inside(world) { crowd } else { 1 });
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<NewLobby>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (clear, replace)
                .chain()
                .in_set(GameSet::Lifecycle)
                .before(player::LifeSystems),
        )
        .add_systems(Update, thin_moves.in_set(GameSet::Present));
}

#[cfg(test)]
mod tests;
