//! The match timeline: what happens as a match goes on.

use valence::prelude::*;

use super::matches::{Match, Phase};
use super::signals::TimelineReached;
use super::GameSet;
use crate::config::{Gameplay, TimelineStep};

/// The ticks until a step of the timeline, if it is still to come.
#[allow(dead_code)] // For features that wait for one step.
pub fn until(gameplay: &Gameplay, step: TimelineStep, elapsed: i64) -> Option<i64> {
    gameplay
        .timeline
        .events
        .iter()
        .filter(|entry| entry.step == step)
        .map(|entry| entry.at_seconds * 20 - elapsed)
        .find(|left| *left >= 0)
}

/// What the sidebar calls a step.
pub fn label(step: TimelineStep) -> &'static str {
    match step {
        TimelineStep::DiamondTwo => "Diamond II",
        TimelineStep::DiamondThree => "Diamond III",
        TimelineStep::EmeraldTwo => "Emerald II",
        TimelineStep::EmeraldThree => "Emerald III",
        TimelineStep::BedsGone => "Bed gone",
        TimelineStep::SuddenDeath => "Sudden Death",
        TimelineStep::TimeUp => "Game End",
    }
}

/// The step that comes next, and the ticks until then.
pub fn next(gameplay: &Gameplay, elapsed: i64) -> Option<(TimelineStep, i64)> {
    gameplay
        .timeline
        .events
        .iter()
        .map(|entry| (entry.step, entry.at_seconds * 20 - elapsed))
        .filter(|(_, left)| *left > 0)
        .min_by_key(|(_, left)| *left)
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

/// At "bed gone", every bed that is left breaks by itself.
fn break_beds(
    mut reached: EventReader<TimelineReached>,
    mut matches: Query<(&mut Match, &mut ChunkLayer), Without<Despawned>>,
) {
    for event in reached.read() {
        if event.step != TimelineStep::BedsGone {
            continue;
        }
        let Ok((mut game, mut chunks)) = matches.get_mut(event.id) else {
            continue;
        };
        let map = game.map.clone();
        for base in &map.bases {
            if std::mem::take(&mut game.teams[base.index].bed) {
                for pos in base.bed_blocks() {
                    chunks.set_block(pos, BlockState::AIR);
                }
            }
        }
    }
}

/// The timeline's own systems.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EventSet;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (run, break_beds)
            .chain()
            .in_set(EventSet)
            .in_set(GameSet::Simulate),
    );
}
