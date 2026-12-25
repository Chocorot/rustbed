//! Placing and digging blocks, and what may be done to a block.

use valence::event_loop::EventLoopUpdate;
use valence::interact_block::InteractBlockEvent;
use valence::prelude::*;
use valence::protocol::packets::play::BlockUpdateS2c;
use valence::protocol::WritePacket;

use super::matches::{Match, MatchId};
use super::player::{Life, PlayerQuery, PlayerQueryItem};
use super::signals::{BedBroken, BlockBroken, BlockPlaced};
use super::{chests, items, physics};
use crate::arena;
use crate::config::Gameplay;

/// The part of a block's height that a bed takes up.
const BED_HEIGHT: f64 = 0.5625;

pub fn is_bed(state: BlockState) -> bool {
    state.to_kind().to_str().ends_with("_bed")
}

/// Whether a new block may take the place of this one.
pub fn is_replaceable(state: BlockState) -> bool {
    state.is_air() || state.is_liquid()
}

/// Whether the block is part of the map, which players cannot break.
#[allow(dead_code)] // For explosions.
pub fn is_map_block(game: &Match, pos: BlockPos) -> bool {
    !game.placed.contains(&pos) && game.map.blocks.get(pos) != BlockState::AIR
}

/// Whether nothing may be put here.
pub fn is_protected(game: &Match, pos: BlockPos) -> bool {
    !game.map.build.contains(pos) || game.map.protected.contains(&pos)
}

fn in_reach(gameplay: &Gameplay, eye: DVec3, block: BlockPos) -> bool {
    eye.distance_squared(arena::center(block)) <= gameplay.combat.block_reach.powi(2)
}

/// Whether any part of a block can be seen. Players often aim at a corner.
fn visible(chunk: &ChunkLayer, eye: DVec3, pos: BlockPos, state: BlockState) -> bool {
    const PARTS: [f64; 3] = [0.05, 0.5, 0.95];
    let height = if is_bed(state) { BED_HEIGHT } else { 1.0 };
    let corner = arena::feet(pos) - DVec3::new(0.5, 0.0, 0.5);
    PARTS.iter().any(|&x| {
        PARTS.iter().any(|&y| {
            PARTS.iter().any(|&z| {
                let part = corner + DVec3::new(x, y * height, z);
                physics::line_of_sight(chunk, eye, part, Some(pos))
            })
        })
    })
}

/// Undoes a placement that the client has already shown: it removed the item
/// from the stack and put the block in the world.
fn refuse(entry: &mut PlayerQueryItem, slot: u16, blocks: &[(BlockPos, BlockState)]) {
    entry.inventory.changed |= 1 << slot;
    for &(position, block_id) in blocks {
        entry
            .client
            .write_packet(&BlockUpdateS2c { position, block_id });
    }
}

/// Runs for every packet, so that the held item and the position are those the
/// player had when placing.
fn place(
    gameplay: Res<Gameplay>,
    mut matches: Query<(&mut Match, &mut ChunkLayer), Without<Despawned>>,
    mut events: EventReader<InteractBlockEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut placed: EventWriter<BlockPlaced>,
) {
    if events.is_empty() {
        return;
    }
    let players: Vec<_> = clients
        .iter()
        .filter(|entry| entry.player.life == Life::Alive)
        .map(|entry| {
            let body = physics::body(entry.position.0, entry.entity_flags.sneaking());
            // Clients do not report very small movements.
            (entry.layer.0, body.min() + 0.03, body.max() - 0.03)
        })
        .collect();
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let slot = if event.hand == Hand::Main {
            entry.held.slot()
        } else {
            items::OFF_HAND
        };
        let stack = entry.inventory.slot(slot);
        let Some(block) = items::placed_block(stack.item).filter(|_| !stack.is_empty()) else {
            continue;
        };
        let remaining = stack.count - 1;
        // A click on a chest opens it instead.
        let main = entry.inventory.slot(entry.held.slot()).is_empty();
        let sneaking = entry.entity_flags.sneaking();
        let clicked = matches.get(entry.layer.0).ok();
        let clicked = clicked.and_then(|(_, layer)| layer.block(event.position));
        if clicked.is_some_and(|block| chests::opens(block.state, sneaking, main)) {
            continue;
        }
        let id: MatchId = entry.layer.0;
        let Ok((mut game, mut layer)) = matches.get_mut(id) else {
            continue;
        };
        let pos = event.position.get_in_direction(event.face);
        let turned = items::facing(block, event.face);
        let block = turned.unwrap_or(block);
        let current = [event.position, pos]
            .map(|pos| (pos, layer.block(pos).map_or(BlockState::AIR, |b| b.state)));
        let [(_, against), (_, replaced)] = current;

        let corner = arena::feet(pos) - DVec3::new(0.5, 0.0, 0.5);
        let occupied = players.iter().any(|&(world, min, max)| {
            world == id && min.cmplt(corner + DVec3::ONE).all() && max.cmpgt(corner).all()
        });
        let eye = physics::eye(entry.position.0, entry.entity_flags.sneaking());
        let allowed = entry.player.alive().is_some()
            && game.playing()
            && turned.is_some()
            && !is_protected(&game, pos)
            && in_reach(&gameplay, eye, pos)
            && !occupied
            && is_replaceable(replaced)
            && !against.is_air();
        if !allowed || layer.set_block(pos, block).is_none() {
            refuse(&mut entry, slot, &current);
            continue;
        }
        game.placed.insert(pos);
        if remaining == 0 {
            entry.inventory.set_slot(slot, ItemStack::EMPTY);
        } else {
            entry.inventory.set_slot_amount(slot, remaining);
        }
        placed.send(BlockPlaced {
            id,
            player: event.client,
            pos,
            block,
        });
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Broken<'w> {
    block: EventWriter<'w, BlockBroken>,
    bed: EventWriter<'w, BedBroken>,
}

fn dig(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut matches: Query<(&mut Match, &mut ChunkLayer), Without<Despawned>>,
    mut events: EventReader<DiggingEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut broken: Broken,
) {
    let tick = server.current_tick();
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let Some(seat) = entry.player.alive() else {
            continue;
        };
        let Ok((mut game, mut layer)) = matches.get_mut(seat.id) else {
            continue;
        };
        if !game.playing() {
            continue;
        }
        let pos = event.position;
        let eye = physics::eye(entry.position.0, entry.entity_flags.sneaking());
        let Some(state) = layer.block(pos).map(|block| block.state) else {
            continue;
        };
        match event.state {
            DiggingState::Start => {
                entry.player.digging = in_reach(&gameplay, eye, pos).then_some((pos, tick));
                continue;
            }
            DiggingState::Abort => {
                entry.player.digging = None;
                continue;
            }
            DiggingState::Stop => {}
        }

        let enemy_bed = game
            .map
            .bases
            .iter()
            .find(|base| {
                base.index != seat.team
                    && game.teams[base.index].bed
                    && base.bed_blocks().contains(&pos)
            })
            .map(|base| (base.index, base.bed_blocks()));
        let item = entry.inventory.slot(entry.held.slot()).item;
        let min_ticks = if enemy_bed.is_some() {
            4
        } else {
            mining_ticks(state, item)
        };
        if entry
            .player
            .digging
            .take()
            .is_some_and(|(started_pos, started)| started_pos == pos && tick - started >= min_ticks)
            && in_reach(&gameplay, eye, pos)
            && visible(&layer, eye, pos, state)
        {
            let event = BlockBroken {
                id: seat.id,
                player: event.client,
                pos,
                block: state,
            };
            if game.placed.remove(&pos) {
                layer.set_block(pos, BlockState::AIR);
                broken.block.send(event);
                continue;
            }
            if let Some((team, blocks)) = enemy_bed {
                game.teams[team].bed = false;
                for bed in blocks {
                    layer.set_block(bed, BlockState::AIR);
                }
                broken.bed.send(BedBroken {
                    id: seat.id,
                    team,
                    breaker: event.player,
                });
                broken.block.send(event);
                continue;
            }
        }
        // Clients remove both halves of a bed.
        let beds = game.map.bases.iter().map(|base| base.bed_blocks());
        let bed = beds.into_iter().find(|bed| bed.contains(&pos));
        for position in bed.unwrap_or([pos, pos]) {
            if let Some(block) = layer.block(position) {
                entry.client.write_packet(&BlockUpdateS2c {
                    position,
                    block_id: block.state,
                });
            }
        }
    }
}

/// The fewest ticks in which a client can break a block.
fn mining_ticks(state: BlockState, item: ItemKind) -> i64 {
    let diamond = item == ItemKind::DiamondPickaxe;
    let pickaxe = diamond || item == ItemKind::WoodenPickaxe;
    match state {
        BlockState::OBSIDIAN if diamond => 180,
        BlockState::OBSIDIAN => 4_900,
        BlockState::TERRACOTTA if diamond => 3,
        BlockState::TERRACOTTA if pickaxe => 6,
        BlockState::TERRACOTTA => 55,
        BlockState::OAK_PLANKS => 55,
        _ if item == ItemKind::Shears => 3,
        _ => 11,
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(EventLoopUpdate, (place, dig).chain());
}

#[cfg(test)]
mod tests;
