//! Placing and digging blocks, and what may be done to a block.

use rand::Rng;
use valence::event_loop::EventLoopUpdate;
use valence::interact_block::InteractBlockEvent;
use valence::prelude::*;
use valence::protocol::packets::play::BlockUpdateS2c;
use valence::protocol::status_effects::StatusEffect;
use valence::protocol::WritePacket;

use super::effects::Effects;
use super::matches::{Match, MatchId};
use super::mining::{self, Digger};
use super::player::{Life, PlayerQuery, PlayerQueryItem};
use super::signals::{BedBroken, BlockBroken, BlockPlaced};
use super::ui::{Priority, ShowActionBar};
use super::{chests, drops, items, physics};
use crate::arena;
use crate::config::{Gameplay, Say, Texts};

/// The part of a block's height that a bed takes up.
const BED_HEIGHT: f64 = 0.5625;

pub fn is_bed(state: BlockState) -> bool {
    state.to_kind().to_str().ends_with("_bed")
}

/// Whether a new block may take the place of this one.
pub fn is_replaceable(state: BlockState) -> bool {
    state.is_air() || state.is_liquid()
}

/// What is left where a placed block goes: air, or the water or lava of the map
/// that it was put into.
pub fn beneath(game: &Match, pos: BlockPos) -> BlockState {
    let state = game.map.blocks.get(pos);
    if state.is_liquid() {
        state
    } else {
        BlockState::AIR
    }
}

/// Whether nothing may be put here.
pub fn is_protected(game: &Match, pos: BlockPos) -> bool {
    game.map.is_protected(pos)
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
        if !allowed || game.set_block(&mut layer, pos, block).is_none() {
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

/// Says why nothing came of placing something in a protected area.
fn explain(
    texts: Res<Texts>,
    matches: Query<(&Match, &ChunkLayer), Without<Despawned>>,
    mut events: EventReader<InteractBlockEvent>,
    clients: Query<PlayerQuery, Without<Despawned>>,
    mut bars: EventWriter<ShowActionBar>,
) {
    for event in events.read() {
        let Ok(entry) = clients.get(event.client) else {
            continue;
        };
        if event.hand == Hand::Off {
            continue;
        }
        let held = entry.inventory.slot(entry.held.slot());
        let tower = items::tag(held) == Some("tower");
        let block = items::placed_block(held.item).is_some();
        let other = matches!(held.item, ItemKind::Tnt | ItemKind::WaterBucket);
        let game = entry
            .player
            .alive()
            .and_then(|seat| matches.get(seat.id).ok());
        let Some((game, layer)) = game.filter(|_| !held.is_empty()) else {
            continue;
        };
        let sneaking = entry.entity_flags.sneaking();
        let clicked = layer.block(event.position);
        if clicked.is_some_and(|block| chests::opens(block.state, sneaking, false)) {
            continue;
        }
        let pos = event.position.get_in_direction(event.face);
        if game.playing() && (block || other || tower) && is_protected(game, pos) {
            bars.send(ShowActionBar {
                player: event.client,
                priority: Priority::Alert,
                text: texts.say(Say::HotbarNoBuilding, &[]),
                ticks: 30,
            });
        }
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Broken<'w> {
    block: EventWriter<'w, BlockBroken>,
    bed: EventWriter<'w, BedBroken>,
}

/// Ticks before a block that was broken can be picked up, as in vanilla.
const DROP_DELAY: i64 = 10;

/// A block that a player broke pops out as its item, whatever broke it.
fn drop_block(commands: &mut Commands, id: MatchId, pos: BlockPos, state: BlockState, tick: i64) {
    let item = state.to_kind().to_item_kind();
    if items::placed_block(item).is_none() {
        return;
    }
    let mut rng = rand::thread_rng();
    let mut aside = || rng.gen_range(-0.1..0.1);
    let at = arena::center(pos) + DVec3::new(aside(), -0.125, aside());
    let velocity = DVec3::new(aside(), 0.2, aside());
    let stack = ItemStack::new(item, 1, None);
    drops::toss(commands, id, at, velocity, stack, tick + DROP_DELAY);
}

#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn dig(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut matches: Query<(&mut Match, &mut ChunkLayer), Without<Despawned>>,
    mut events: EventReader<DiggingEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    effects: Query<&Effects>,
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
        let effects = effects.get(event.client).ok();
        let speed = digging(&gameplay, &layer, &entry, effects, state);
        let leniency = gameplay.speeds.mining_leniency;
        // A block that breaks at once is only ever started on.
        let at_once = mining::ticks(speed, leniency) == 0;
        match event.state {
            DiggingState::Start => {
                entry.player.digging = in_reach(&gameplay, eye, pos).then_some((pos, tick));
                entry.player.dig_speed = speed;
                if !at_once {
                    continue;
                }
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
        // Landing or surfacing during a dig speeds the client up only from
        // then on, so the faster of the two ends is taken.
        let min_ticks = mining::ticks(speed.max(entry.player.dig_speed), leniency);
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
                let beneath = beneath(&game, pos);
                game.set_block(&mut layer, pos, beneath);
                drop_block(&mut commands, seat.id, pos, state, tick);
                broken.block.send(event);
                continue;
            }
            if let Some((team, blocks)) = enemy_bed {
                game.teams[team].bed = false;
                for bed in blocks {
                    game.set_block(&mut layer, bed, BlockState::AIR);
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

/// The part of a block that this player breaks off in a tick, as it is now.
fn digging(
    gameplay: &Gameplay,
    layer: &ChunkLayer,
    entry: &PlayerQueryItem,
    effects: Option<&Effects>,
    state: BlockState,
) -> f64 {
    let held = entry.inventory.slot(entry.held.slot());
    let eye = physics::eye(entry.position.0, entry.entity_flags.sneaking());
    let level = |effect| effects.map_or(0, |effects| effects.level(effect));
    let digger = Digger {
        item: held.item,
        efficiency: items::enchantment(held, "efficiency").clamp(0, 10) as u8,
        haste: level(StatusEffect::Haste),
        fatigue: level(StatusEffect::MiningFatigue),
        head_in_water: physics::in_water(layer, eye),
        on_ground: entry.ground.0,
    };
    mining::progress(state, digger, gameplay.speeds.haste_per_level)
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(EventLoopUpdate, (explain, place, dig).chain());
}

#[cfg(test)]
mod tests;
