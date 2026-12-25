//! The match timeline: what happens as a match goes on.

use valence::prelude::*;

use super::matches::{Match, Phase};
use super::signals::TimelineReached;
use super::GameSet;
use crate::config::{Gameplay, TimelineStep};

/// The ticks until a step of the timeline, if it is still to come.
pub fn until(gameplay: &Gameplay, step: TimelineStep, elapsed: i64) -> Option<i64> {
    gameplay
        .timeline
        .events
        .iter()
        .filter(|entry| entry.step == step)
        .map(|entry| entry.at_seconds * 20 - elapsed)
        .find(|left| *left >= 0)
}

fn run(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<(Entity, &Match), Without<Despawned>>,
    mut reached: EventWriter<TimelineReached>,
) {
    for (id, game) in &matches {
        let Phase::Playing { started } = game.phase else {
            continue;
        };
        let elapsed = server.current_tick() - started;
        for entry in &gameplay.timeline.events {
            if elapsed == entry.at_seconds * 20 {
                reached.send(TimelineReached {
                    id,
                    step: entry.step,
                });
            }
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, run.in_set(GameSet::Simulate));
}
