//! The world of the lobby, and changing it for another while people play.

use rustgate_sdk::crowd::Crowded;
use rustgate_sdk::worlds::{self, Leaving};
use valence::prelude::*;

use super::player::{self, PlayerQuery};
use super::{GameSet, Layers};
use crate::maps::Lobby;

/// How long the old world stays, until every client is in the new one.
const LEAVING_TICKS: i64 = 20;

/// Takes this lobby in place of the present one. Everyone in the old one goes
/// along; matches go on.
#[derive(Event)]
pub struct NewLobby(pub Lobby);

/// `scenery` adds what stands in it after this.
pub fn setup(
    mut commands: Commands,
    lobby: Res<Lobby>,
    server: Res<Server>,
    dimensions: Res<DimensionTypeRegistry>,
    biomes: Res<BiomeRegistry>,
) {
    let lobby = commands
        .spawn((lobby.layer(&dimensions, &biomes, &server), Crowded))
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
        .spawn((new.layer(&dimensions, &biomes, &server), Crowded))
        .id();
    for (entity, mut entry) in &mut players {
        if entry.chunks.0 == old {
            player::return_to_lobby(&mut commands, entity, &mut entry, layers.lobby, tick);
        }
    }
    let gone = Leaving::after(tick, LEAVING_TICKS);
    commands.entity(old).insert(gone).remove::<Crowded>();
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<NewLobby>()
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            replace
                .in_set(GameSet::Lifecycle)
                .after(worlds::clear)
                .before(player::LifeSystems),
        );
}

#[cfg(test)]
mod tests;
