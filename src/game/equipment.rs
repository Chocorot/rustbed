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
//! The system is private, so it is found by its name in the graph of the schedule.

use valence::entity::InitEntitiesSet;
use valence::layer::UpdateLayersPreClientSet;
use valence::prelude::*;

const UPDATE: &str = "valence_equipment::update_equipment";

/// Needs Valence's plugins before it.
pub(super) fn plugin(app: &mut App) {
    let update = app
        .get_schedule(PostUpdate)
        .and_then(|schedule| {
            let mut systems = schedule.graph().systems();
            let (_, system, _) = systems.find(|(_, system, _)| system.name() == UPDATE)?;
            // The set that Bevy makes for each system, which holds only that one.
            system.default_system_sets().pop()
        })
        .unwrap_or_else(|| panic!("Valence has no {UPDATE} in PostUpdate"));
    app.configure_sets(
        PostUpdate,
        (
            InitEntitiesSet.before(update),
            UpdateLayersPreClientSet.after(update),
        ),
    );
}

#[cfg(test)]
mod tests;
