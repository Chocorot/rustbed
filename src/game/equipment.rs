//! Others see what someone wears and holds in the tick in which it changes.
//!
//! Valence's `update_equipment` writes that into the layer of the world, but Valence only
//! says that it runs before the packets are flushed. Bevy sorts the rest anew at each start
//! of the program, and two of the orders lose what was written:
//!
//! - Before a new entity has its number, it is written for entity -1, which nobody has.
//!   Nothing else tells those who are near what the new one wears. With all threads this
//!   was the usual order: the blocks over the generators were missing.
//! - After the layers were made ready, it is thrown away with them. A debug build stops
//!   there with `assertion failed: !self.is_ready`.
//!
//! Valence also forgets those who stand still. A client that is shown an entity should be
//! told all that it wears, which `on_entity_load` does for each `LoadEntityForClientEvent`.
//! But Valence sends that event only when the view or the layers of the client change, not
//! when the entity comes to the client: an enemy who walked up to someone wore nothing.
//! `tell_of_arrivals` sends the event for those.
//!
//! Valence's systems are private, so they are found by name in the graph of the schedule.

use valence::client::{
    LoadEntityForClientEvent, OldView, OldVisibleEntityLayers, UpdateClientsSet,
};
use valence::entity::{InitEntitiesSet, OldEntityLayerId, OldPosition};
use valence::layer::UpdateLayersPreClientSet;
use valence::prelude::bevy_ecs::schedule::InternedSystemSet;
use valence::prelude::*;

const UPDATE: &str = "valence_equipment::update_equipment";
const LOAD: &str = "valence_equipment::on_entity_load";

/// The set that Bevy makes for each system, which holds only that one.
fn set_of(app: &App, name: &str) -> InternedSystemSet {
    app.get_schedule(PostUpdate)
        .and_then(|schedule| {
            let mut systems = schedule.graph().systems();
            let (_, system, _) = systems.find(|(_, system, _)| system.name() == name)?;
            system.default_system_sets().pop()
        })
        .unwrap_or_else(|| panic!("Valence has no {name} in PostUpdate"))
}

type Wearer<'a> = (
    Entity,
    Ref<'a, Equipment>,
    &'a Position,
    &'a OldPosition,
    &'a EntityLayerId,
    &'a OldEntityLayerId,
);

type Moved = (
    Without<Despawned>,
    Or<(Changed<Position>, Changed<EntityLayerId>)>,
);

/// Finds the clients that Valence's `handle_layer_messages` is about to show an entity,
/// by the same rules: what the client saw a tick ago counts, as Valence itself sends the
/// event for what a change of the client's own view shows.
fn tell_of_arrivals(
    entities: Query<Wearer, Moved>,
    clients: Query<(Entity, OldView, &OldVisibleEntityLayers), With<Client>>,
    mut shown: EventWriter<LoadEntityForClientEvent>,
) {
    for (entity, worn, position, old_position, layer, old_layer) in &entities {
        // `update_equipment` tells everyone near what a new entity wears.
        if worn.is_default() || worn.is_added() {
            continue;
        }
        let (layer, old_layer) = (layer.0, old_layer.get());
        let chunk = ChunkPos::from(position.0);
        let old_chunk = ChunkPos::from(old_position.get());
        if layer == old_layer && chunk == old_chunk {
            continue;
        }
        for (client, view, layers) in &clients {
            let (view, layers) = (view.get(), layers.get());
            if client == entity || !layers.contains(&layer) || !view.contains(chunk) {
                continue;
            }
            let had = if layer == old_layer {
                view.contains(old_chunk)
            } else {
                layers.contains(&old_layer)
            };
            if !had {
                shown.send(LoadEntityForClientEvent {
                    client,
                    entity_loaded: entity,
                });
            }
        }
    }
}

/// Needs Valence's plugins before it.
pub(super) fn plugin(app: &mut App) {
    let update = set_of(app, UPDATE);
    let load = set_of(app, LOAD);
    app.configure_sets(
        PostUpdate,
        (
            InitEntitiesSet.before(update),
            UpdateLayersPreClientSet.after(update),
            // After all that shows entities, so in the same tick and behind their spawn.
            UpdateClientsSet.before(load),
        ),
    )
    .add_systems(
        PostUpdate,
        tell_of_arrivals
            .after(InitEntitiesSet)
            .before(UpdateClientsSet),
    );
}

#[cfg(test)]
mod tests;
