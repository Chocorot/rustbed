//! Water from buckets. It flows as in Minecraft: seven blocks wide, over edges
//! and towards the nearest drop, and drains when its source is gone. The water
//! of a map stands still.

use std::collections::{HashMap, HashSet};

use valence::interact_block::InteractBlockEvent;
use valence::prelude::*;

use super::matches::Match;
use super::player::PlayerQuery;
use super::signals::{BlockPlaced, WaterPoured};
use super::utility::{aimed, correct, take_one};
use super::{blocks, physics::Solids, GameSet};
use crate::config::Gameplay;

/// Ticks between two steps of a flow.
const STEP: i64 = 5;
/// Ticks between two looks at water that has settled.
const LOOK: i64 = 20;
/// The most sources of a match. One more dries the oldest.
const MOST: usize = 64;
/// How far water looks for a drop.
const SIGHT: u32 = 4;

const SOURCE: u8 = 0;
/// The thinnest water, which goes no farther.
const LAST: u8 = 7;
const FALLING: u8 = 8;

const SIDES: [Direction; 4] = [
    Direction::North,
    Direction::East,
    Direction::South,
    Direction::West,
];

struct Source {
    pos: BlockPos,
    /// When it dries by itself.
    until: Option<i64>,
}

/// The water that players poured into a match.
#[derive(Component, Default)]
pub struct Waters {
    /// The level of each block of it, as in the block's state.
    levels: HashMap<BlockPos, u8>,
    /// Oldest first.
    sources: Vec<Source>,
    settled: bool,
}

fn water(level: u8) -> BlockState {
    const LEVELS: [PropValue; 9] = [
        PropValue::_0,
        PropValue::_1,
        PropValue::_2,
        PropValue::_3,
        PropValue::_4,
        PropValue::_5,
        PropValue::_6,
        PropValue::_7,
        PropValue::_8,
    ];
    BlockState::WATER.set(PropName::Level, LEVELS[usize::from(level)])
}

/// Where water can be.
struct Ground<'a> {
    game: &'a Match,
    layer: &'a ChunkLayer,
    levels: &'a HashMap<BlockPos, u8>,
}

impl Ground<'_> {
    /// Whether water can be here, or is already.
    fn open(&self, pos: BlockPos) -> bool {
        let free = |state: BlockState| state.is_air() || self.levels.contains_key(&pos);
        f64::from(pos.y) >= self.game.map.void_height
            && self.layer.state(pos).is_some_and(free)
            && !blocks::is_protected(self.game, pos)
    }

    /// Whether water above this falls into it.
    fn drop(&self, pos: BlockPos) -> bool {
        self.open(pos)
            || f64::from(pos.y) < self.game.map.void_height
            || self.layer.state(pos).is_some_and(|state| state.is_liquid())
    }

    /// The steps to the nearest drop, coming `from` a side.
    fn distance(&self, pos: BlockPos, from: Direction, steps: u32) -> u32 {
        if self.drop(pos.get_in_direction(Direction::Down)) {
            return steps;
        }
        if steps >= SIGHT {
            return u32::MAX;
        }
        SIDES
            .into_iter()
            .filter(|side| *side != from)
            .map(|side| (side, pos.get_in_direction(side)))
            .filter(|(_, next)| self.open(*next))
            .map(|(side, next)| self.distance(next, opposite(side), steps + 1))
            .min()
            .unwrap_or(u32::MAX)
    }

    /// Where water of this level goes to the sides.
    fn spread(&self, pos: BlockPos, level: u8) -> Vec<BlockPos> {
        let falls = self.drop(pos.get_in_direction(Direction::Down));
        if level == LAST || (level != SOURCE && falls) {
            return Vec::new();
        }
        let ways: Vec<_> = SIDES
            .into_iter()
            .map(|side| (side, pos.get_in_direction(side)))
            .filter(|(_, next)| self.open(*next))
            .map(|(side, next)| (next, self.distance(next, opposite(side), 1)))
            .collect();
        let nearest = ways.iter().map(|(_, distance)| *distance).min();
        ways.into_iter()
            .filter(|(_, distance)| Some(*distance) == nearest)
            .map(|(next, _)| next)
            .collect()
    }
}

fn opposite(side: Direction) -> Direction {
    match side {
        Direction::North => Direction::South,
        Direction::South => Direction::North,
        Direction::East => Direction::West,
        Direction::West => Direction::East,
        Direction::Up => Direction::Down,
        Direction::Down => Direction::Up,
    }
}

impl Waters {
    /// Adds a source. The caller puts the block there.
    fn pour(&mut self, pos: BlockPos, until: Option<i64>) {
        self.sources.retain(|source| source.pos != pos);
        if self.sources.len() >= MOST {
            self.sources.remove(0);
        }
        self.sources.push(Source { pos, until });
        self.levels.insert(pos, SOURCE);
        self.settled = false;
    }

    /// The levels after one more step.
    fn next(&self, game: &Match, layer: &ChunkLayer) -> HashMap<BlockPos, u8> {
        let ground = Ground {
            game,
            layer,
            levels: &self.levels,
        };
        let mut next: HashMap<BlockPos, u8> = HashMap::new();
        let mut reach = |pos: BlockPos, level: u8| {
            let there = next.entry(pos).or_insert(level);
            // What falls in from above counts for more than what comes from a side.
            *there = match (*there, level) {
                (SOURCE, _) | (_, SOURCE) => SOURCE,
                (FALLING, _) | (_, FALLING) => FALLING,
                (a, b) => a.min(b),
            };
        };
        for source in &self.sources {
            reach(source.pos, SOURCE);
        }
        for (&pos, &level) in &self.levels {
            let below = pos.get_in_direction(Direction::Down);
            if ground.open(below) {
                reach(below, FALLING);
            }
            let strength = if level == FALLING { SOURCE } else { level };
            for side in ground.spread(pos, level) {
                reach(side, strength + 1);
            }
        }
        next
    }

    /// Flows or drains by one block.
    fn step(&mut self, game: &mut Match, layer: &mut ChunkLayer, tick: i64) {
        // Someone may have built into it since.
        let wet = |pos: BlockPos| {
            let state = layer.state(pos);
            state.is_some_and(|state| state.to_kind() == BlockKind::Water)
        };
        self.levels.retain(|pos, _| wet(*pos));
        let levels = &self.levels;
        self.sources.retain(|source| {
            levels.contains_key(&source.pos) && source.until.is_none_or(|until| tick < until)
        });
        let next = self.next(game, layer);
        self.settled = next == self.levels;
        for pos in self.levels.keys().filter(|pos| !next.contains_key(pos)) {
            game.set_block(layer, *pos, BlockState::AIR);
        }
        for (pos, level) in &next {
            if self.levels.get(pos) != Some(level) {
                game.set_block(layer, *pos, water(*level));
            }
        }
        self.levels = next;
    }

    /// Takes all water that is near a sponge.
    fn soak(&mut self, game: &mut Match, layer: &mut ChunkLayer, sponge: BlockPos, reach: i32) {
        let near = |pos: BlockPos| {
            let apart = |a: i32, b: i32| (a - b).abs() <= reach;
            apart(pos.x, sponge.x) && apart(pos.y, sponge.y) && apart(pos.z, sponge.z)
        };
        self.sources.retain(|source| !near(source.pos));
        let gone: HashSet<_> = self.levels.keys().copied().filter(|p| near(*p)).collect();
        for pos in gone {
            self.levels.remove(&pos);
            let wet = layer
                .state(pos)
                .is_some_and(|state| state.to_kind() == BlockKind::Water);
            if wet {
                game.set_block(layer, pos, BlockState::AIR);
            }
        }
        self.settled = false;
    }
}

fn add(mut commands: Commands, matches: Query<Entity, Added<Match>>) {
    for id in &matches {
        commands.entity(id).insert(Waters::default());
    }
}

fn pour(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut matches: Query<(&mut Match, &mut ChunkLayer, &mut Waters), Without<Despawned>>,
    mut events: EventReader<InteractBlockEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut poured: EventWriter<WaterPoured>,
) {
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let id = entry.layer.0;
        let Ok((mut game, mut layer, mut waters)) = matches.get_mut(id) else {
            continue;
        };
        let Some((slot, pos)) = aimed(&gameplay, &layer, &entry, event) else {
            continue;
        };
        if entry.inventory.slot(slot).item != ItemKind::WaterBucket {
            continue;
        }
        let free = layer.state(pos).is_some_and(|state| {
            let flowing = waters.levels.get(&pos).is_some_and(|l| *l != SOURCE);
            state.is_air() || (flowing && state.to_kind() == BlockKind::Water)
        });
        if !game.playing() || !free || blocks::is_protected(&game, pos) {
            correct(&mut entry, &layer, pos);
            continue;
        }
        let lasts = gameplay.items.water_ticks;
        let until = (lasts > 0).then(|| server.current_tick() + lasts);
        game.set_block(&mut layer, pos, water(SOURCE));
        waters.pour(pos, until);
        take_one(&mut entry, slot);
        poured.send(WaterPoured {
            id,
            player: event.client,
            pos,
        });
    }
}

fn flow(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut placed: EventReader<BlockPlaced>,
    mut matches: Query<(&mut Match, &mut ChunkLayer, &mut Waters), Without<Despawned>>,
) {
    for event in placed.read().filter(|e| e.block == BlockState::SPONGE) {
        if let Ok((mut game, mut layer, mut waters)) = matches.get_mut(event.id) {
            let reach = gameplay.items.sponge_reach;
            waters.soak(&mut game, &mut layer, event.pos, reach);
        }
    }
    let tick = server.current_tick();
    if tick % STEP != 0 {
        return;
    }
    for (mut game, mut layer, mut waters) in &mut matches {
        // Settled water looks now and then whether a block near it has changed.
        let due = !waters.settled || tick % LOOK == 0;
        if due && !waters.levels.is_empty() && game.playing() {
            waters.step(&mut game, &mut layer, tick);
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, add.in_set(GameSet::Lifecycle))
        .add_systems(Update, pour.in_set(GameSet::Act))
        .add_systems(Update, flow.in_set(GameSet::Simulate));
}

#[cfg(test)]
mod tests;
