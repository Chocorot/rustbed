//! The compact pop-up tower: a narrow shaft of wool with a door towards the player
//! and a ladder on its back wall, and a wide roof with battlements on top. It is
//! built over a few seconds, in the shape that Hypixel's has.

use valence::interact_block::InteractBlockEvent;
use valence::prelude::*;

use super::matches::{Match, MatchScoped};
use super::player::PlayerQuery;
use super::signals::TowerGrown;
use super::utility::{aimed, correct, take_one};
use super::{blocks, items, physics, GameSet};
use crate::arena;
use crate::config::Gameplay;

const BLOCKS_PER_TICK: usize = 2;
/// How often a place that a player stands in is tried again, once a tick.
const TRIES: u32 = 40;

#[derive(Component)]
struct Tower {
    owner: Entity,
    /// What is left to build, last first.
    blocks: Vec<(BlockPos, BlockState)>,
    /// What a player stood in the way of.
    blocked: Vec<(BlockPos, BlockState)>,
    tries: u32,
}

/// The blocks of a tower whose ladder starts at `foot`, put up by a player who
/// looks towards `forward`. Lowest first.
fn plan(foot: BlockPos, forward: Direction, wool: BlockState) -> Vec<(BlockPos, BlockState)> {
    let (ahead, side, facing) = match forward {
        Direction::North => ([0, -1], [1, 0], PropValue::South),
        Direction::South => ([0, 1], [-1, 0], PropValue::North),
        Direction::West => ([-1, 0], [0, -1], PropValue::East),
        _ => ([1, 0], [0, 1], PropValue::West),
    };
    let ladder = BlockState::LADDER.set(PropName::Facing, facing);
    // `depth` counts from the ladder: the wall behind it is at 1, the one with
    // the door at -2.
    let at = |across: i32, up: i32, depth: i32| {
        BlockPos::new(
            foot.x + ahead[0] * depth + side[0] * across,
            foot.y + up,
            foot.z + ahead[1] * depth + side[1] * across,
        )
    };
    let mut plan = Vec::new();
    // The shaft has no corners.
    for up in 0..5 {
        for depth in -2..=1 {
            for across in -2..=2i32 {
                let side = across.abs() == 2 && (-1..=0).contains(&depth);
                let wall = across.abs() <= 1 && (depth == -2 || depth == 1);
                let doorway = across == 0 && depth == -2 && up < 3;
                if side || (wall && !doorway) {
                    plan.push((at(across, up, depth), wool));
                }
            }
        }
        plan.push((at(0, up, 0), ladder));
    }
    for depth in -2..=1 {
        for across in -2..=2 {
            let hole = across == 0 && depth == 0;
            plan.push((at(across, 5, depth), if hole { ladder } else { wool }));
        }
    }
    // The battlements stand out around the roof: posts three high, joined in
    // the middle.
    let mut rim = |across, depth, post: bool| {
        let heights = if post { 5..=7 } else { 6..=6 };
        plan.extend(heights.map(|up| (at(across, up, depth), wool)));
    };
    for across in [3, -3] {
        for depth in -2..=1 {
            rim(across, depth, depth == -2 || depth == 1);
        }
    }
    for depth in [2, -3] {
        for across in -2..=2 {
            rim(across, depth, across % 2 == 0);
        }
    }
    plan
}

fn forward(yaw: f32) -> Direction {
    match ((yaw / 90.0).round() as i32).rem_euclid(4) {
        0 => Direction::South,
        1 => Direction::West,
        2 => Direction::North,
        _ => Direction::East,
    }
}

fn start(
    mut commands: Commands,
    gameplay: Res<Gameplay>,
    matches: Query<(&Match, &ChunkLayer), Without<Despawned>>,
    mut events: EventReader<InteractBlockEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    towers: Query<&Tower, Without<Despawned>>,
) {
    let mut started = Vec::new();
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let id = entry.layer.0;
        let Ok((game, layer)) = matches.get(id) else {
            continue;
        };
        let Some((slot, pos)) = aimed(&gameplay, layer, &entry, event) else {
            continue;
        };
        if items::tag(entry.inventory.slot(slot)) != Some("tower") {
            continue;
        }
        let busy = started.contains(&event.client)
            || towers.iter().any(|tower| tower.owner == event.client);
        let free = layer.block(pos).is_some_and(|block| block.state.is_air());
        correct(&mut entry, layer, pos);
        if busy || !free || !game.playing() || blocks::is_protected(game, pos) {
            continue;
        }
        let Some(team) = entry.player.team else {
            continue;
        };
        let wool = game.base(team).wool().1;
        let mut blocks = plan(pos, forward(entry.look.yaw), wool);
        blocks.reverse();
        take_one(&mut entry, slot);
        started.push(event.client);
        let tower = Tower {
            owner: event.client,
            blocks,
            blocked: Vec::new(),
            tries: 0,
        };
        commands.spawn((tower, MatchScoped(id)));
    }
}

/// Builds a few blocks of each tower. Places that are taken or protected are left
/// out, and those with a player in them wait for a while.
fn build(
    mut commands: Commands,
    mut matches: Query<(&mut Match, &mut ChunkLayer), Without<Despawned>>,
    mut towers: Query<(Entity, &mut Tower, &MatchScoped), Without<Despawned>>,
    clients: Query<PlayerQuery, Without<Despawned>>,
    mut grown: EventWriter<TowerGrown>,
) {
    for (entity, mut tower, scope) in &mut towers {
        let Ok((mut game, mut layer)) = matches.get_mut(scope.0) else {
            continue;
        };
        if tower.blocks.is_empty() {
            if tower.blocked.is_empty() || tower.tries >= TRIES {
                commands.entity(entity).insert(Despawned);
                continue;
            }
            tower.tries += 1;
            tower.blocks = std::mem::take(&mut tower.blocked);
        }
        let mut built = 0;
        while built < BLOCKS_PER_TICK {
            let Some((pos, block)) = tower.blocks.pop() else {
                break;
            };
            let corner = arena::feet(pos) - DVec3::new(0.5, 0.0, 0.5);
            let occupied = clients.iter().any(|entry| {
                let body = physics::body(entry.position.0, entry.entity_flags.sneaking());
                entry.layer.0 == scope.0
                    && entry.player.alive().is_some()
                    && body.min().cmplt(corner + DVec3::ONE).all()
                    && body.max().cmpgt(corner).all()
            });
            let free = layer.block(pos).is_some_and(|there| there.state.is_air());
            if !game.playing() || !free || blocks::is_protected(&game, pos) {
                continue;
            }
            // A ladder has no solid shape to stand in.
            if occupied && block.to_kind() != BlockKind::Ladder {
                tower.blocked.push((pos, block));
                continue;
            }
            game.set_block(&mut layer, pos, block);
            game.placed.insert(pos);
            // One sound a tick is enough.
            if built == 0 {
                grown.send(TowerGrown { id: scope.0, pos });
            }
            built += 1;
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (start, build).chain().in_set(GameSet::Act));
}

#[cfg(test)]
mod tests;
