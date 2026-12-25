//! The compact pop-up tower: a small wool tower with a door facing the player
//! and a ladder inside, built over a few ticks.

use valence::interact_block::InteractBlockEvent;
use valence::prelude::*;

use super::matches::{Match, MatchScoped};
use super::player::PlayerQuery;
use super::signals::BlockPlaced;
use super::utility::{aimed, correct, take_one};
use super::{blocks, items, physics, GameSet};
use crate::arena;
use crate::config::Gameplay;

const BLOCKS_PER_TICK: usize = 6;

#[derive(Component)]
struct Tower {
    owner: Entity,
    /// What is left to build, last first.
    blocks: Vec<(BlockPos, BlockState)>,
}

/// The blocks of a tower whose door is at `door`, seen by a player who looks
/// towards `forward`. Lowest first.
fn plan(door: BlockPos, forward: Direction, wool: BlockState) -> Vec<(BlockPos, BlockState)> {
    let (ahead, side, facing) = match forward {
        Direction::North => ([0, -1], [1, 0], PropValue::South),
        Direction::South => ([0, 1], [-1, 0], PropValue::North),
        Direction::West => ([-1, 0], [0, -1], PropValue::East),
        _ => ([1, 0], [0, 1], PropValue::West),
    };
    let ladder = BlockState::LADDER.set(PropName::Facing, facing);
    // `depth` counts from the wall with the door, `across` from its middle.
    let at = |across: i32, up: i32, depth: i32| {
        BlockPos::new(
            door.x + ahead[0] * depth + side[0] * across,
            door.y + up,
            door.z + ahead[1] * depth + side[1] * across,
        )
    };
    let mut plan = Vec::new();
    for up in 0..=5 {
        for depth in 0..5 {
            for across in -2..=2i32 {
                let wall = across.abs() == 2 || depth == 0 || depth == 4;
                let hole = across == 0 && depth == 3;
                let doorway = across == 0 && depth == 0 && up < 2;
                let block = match up {
                    // The floor of the top, with the way up through it.
                    4 if !hole => wool,
                    // Battlements: every other block of the rim.
                    5 if wall && (across + depth) % 2 == 0 => wool,
                    5 => continue,
                    _ if wall && !doorway => wool,
                    _ if hole => ladder,
                    _ => continue,
                };
                plan.push((at(across, up, depth), block));
            }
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
        };
        commands.spawn((tower, MatchScoped(id)));
    }
}

/// Builds a few blocks of each tower. Places that are taken, protected or have
/// a player in them are left out.
fn build(
    mut commands: Commands,
    mut matches: Query<(&mut Match, &mut ChunkLayer), Without<Despawned>>,
    mut towers: Query<(Entity, &mut Tower, &MatchScoped), Without<Despawned>>,
    clients: Query<PlayerQuery, Without<Despawned>>,
    mut placed: EventWriter<BlockPlaced>,
) {
    for (entity, mut tower, scope) in &mut towers {
        let Ok((mut game, mut layer)) = matches.get_mut(scope.0) else {
            continue;
        };
        let mut built = 0;
        while built < BLOCKS_PER_TICK {
            let Some((pos, block)) = tower.blocks.pop() else {
                commands.entity(entity).insert(Despawned);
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
                continue;
            }
            layer.set_block(pos, block);
            game.placed.insert(pos);
            // One sound a tick is enough.
            if built == 0 {
                placed.send(BlockPlaced {
                    id: scope.0,
                    player: tower.owner,
                    pos,
                    block,
                });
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
