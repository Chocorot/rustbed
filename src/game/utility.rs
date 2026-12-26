//! Items with a use of their own: food and drink, water, sponges and the
//! player tracker. `tower` and `mobs` hold the other two kinds.

use valence::event_loop::PacketEvent;
use valence::interact_block::InteractBlockEvent;
use valence::inventory::InventoryKind;
use valence::nbt::{Compound, List, Value};
use valence::prelude::*;
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::{
    BlockUpdateS2c, PlayerActionC2s, PlayerInteractItemC2s, PlayerSpawnPositionS2c,
    UpdateSelectedSlotC2s,
};
use valence::protocol::status_effects::StatusEffect;
use valence::protocol::WritePacket;

use super::effects::ApplyEffect;
use super::matches::{Match, MatchScoped};
use super::player::{PlayerQuery, PlayerQueryItem};
use super::shop::{self, Menu, Page};
use super::signals::BlockPlaced;
use super::traps::TrapImmunity;
use super::{blocks, items, physics, GameSet};
use crate::arena;
use crate::config::{Gameplay, Items, Say, Texts};

/// How long eating and drinking take.
const CONSUME_TICKS: i64 = 32;
/// Something being eaten or drunk.
#[derive(Component)]
struct Consuming {
    slot: u16,
    stack: ItemStack,
    until: i64,
}

/// A block that goes away by itself.
#[derive(Component)]
struct Fading {
    pos: BlockPos,
    state: BlockState,
    until: i64,
}

/// The team whose players a tracker points at.
#[derive(Component, Clone, Copy)]
pub struct Tracking(pub usize);

fn consumable(stack: &ItemStack) -> bool {
    !stack.is_empty()
        && matches!(
            stack.item,
            ItemKind::GoldenApple | ItemKind::Potion | ItemKind::MilkBucket
        )
}

/// The key of what a drink does.
const EFFECTS: &str = "CustomPotionEffects";

/// A drink with one effect: which, its level and its seconds.
pub fn potion(
    count: i8,
    (effect, level, seconds): (StatusEffect, u8, i32),
    color: i32,
) -> ItemStack {
    let mut entry = Compound::new();
    entry.insert("Id", i32::from(effect.to_raw()));
    entry.insert("Amplifier", (level - 1) as i8);
    entry.insert("Duration", seconds * 20);
    let mut nbt = Compound::new();
    nbt.insert(EFFECTS, List::Compound(vec![entry]));
    nbt.insert("CustomPotionColor", color);
    ItemStack::new(ItemKind::Potion, count, Some(nbt))
}

/// What eating or drinking something gives: effects, levels and ticks.
fn effects_of(stack: &ItemStack, rules: &Items) -> Vec<(StatusEffect, u8, i64)> {
    match stack.item {
        ItemKind::GoldenApple => vec![
            (
                StatusEffect::Regeneration,
                rules.apple_regeneration_level,
                rules.apple_regeneration_ticks,
            ),
            (StatusEffect::Absorption, 1, rules.apple_absorption_ticks),
        ],
        ItemKind::Potion => {
            let listed = stack.nbt.as_ref().and_then(|nbt| nbt.get(EFFECTS));
            let Some(Value::List(List::Compound(entries))) = listed else {
                return Vec::new();
            };
            let effects = entries.iter().filter_map(|entry| {
                let (Some(Value::Int(id)), Some(Value::Byte(above)), Some(Value::Int(ticks))) = (
                    entry.get("Id"),
                    entry.get("Amplifier"),
                    entry.get("Duration"),
                ) else {
                    return None;
                };
                let effect = StatusEffect::from_raw(u16::try_from(*id).ok()?)?;
                Some((effect, u8::try_from(*above).ok()? + 1, i64::from(*ticks)))
            });
            effects.collect()
        }
        _ => Vec::new(),
    }
}

/// Starts and stops eating as the client says.
fn inputs(
    mut commands: Commands,
    server: Res<Server>,
    matches: Query<&Match, Without<Despawned>>,
    mut packets: EventReader<PacketEvent>,
    mut clients: Query<(PlayerQuery, Has<Consuming>), Without<Despawned>>,
) {
    for event in packets.read() {
        let Ok((mut entry, busy)) = clients.get_mut(event.client) else {
            continue;
        };
        if let Some(used) = event.decode::<PlayerInteractItemC2s>() {
            let slot = match used.hand {
                Hand::Main => entry.held.slot(),
                Hand::Off => items::OFF_HAND,
            };
            let stack = entry.inventory.slot(slot).clone();
            let playing = entry
                .player
                .alive()
                .is_some_and(|seat| matches.get(seat.id).is_ok_and(Match::playing));
            if playing && !busy && consumable(&stack) {
                entry.flags.set_using_item(true);
                entry.flags.set_off_hand_active(used.hand == Hand::Off);
                commands.entity(event.client).insert(Consuming {
                    slot,
                    stack,
                    until: server.current_tick() + CONSUME_TICKS,
                });
            }
        } else if busy
            && (event.decode::<UpdateSelectedSlotC2s>().is_some()
                || event
                    .decode::<PlayerActionC2s>()
                    .is_some_and(|packet| packet.action == PlayerAction::ReleaseUseItem))
        {
            entry.flags.set_using_item(false);
            commands.entity(event.client).remove::<Consuming>();
        }
    }
}

/// Finishes what has been eaten or drunk for long enough.
fn consume(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut clients: Query<(Entity, PlayerQuery, &Consuming), Without<Despawned>>,
    mut apply: EventWriter<ApplyEffect>,
) {
    let tick = server.current_tick();
    for (entity, mut entry, meal) in &mut clients {
        let held = meal.slot == items::OFF_HAND || entry.held.slot() == meal.slot;
        let there = entry.inventory.slot(meal.slot);
        let same = there.item == meal.stack.item && there.nbt == meal.stack.nbt;
        let interrupted = entry.player.alive().is_none() || !held || !same || there.is_empty();
        if !interrupted && tick < meal.until {
            continue;
        }
        entry.flags.set_using_item(false);
        commands.entity(entity).remove::<Consuming>();
        if interrupted {
            continue;
        }
        take_one(&mut entry, meal.slot);
        for (effect, level, ticks) in effects_of(&meal.stack, &gameplay.items) {
            apply.send(ApplyEffect {
                player: entity,
                effect,
                level,
                ticks,
            });
        }
        if meal.stack.item == ItemKind::MilkBucket {
            commands
                .entity(entity)
                .insert(TrapImmunity(tick + gameplay.items.milk_ticks));
        }
    }
}

/// Takes one item out of a slot and tells the client, which has guessed.
pub fn take_one(entry: &mut PlayerQueryItem, slot: u16) {
    let stack = entry.inventory.slot(slot).clone();
    let left = if stack.count > 1 {
        let count = stack.count - 1;
        stack.with_count(count)
    } else {
        ItemStack::EMPTY
    };
    entry.inventory.set_slot(slot, left);
    entry.inventory.changed = u64::MAX;
}

/// A right click on a block with an item in the hand, by a player who is in a
/// match and could use it: the slot and the block next to the clicked face.
pub fn aimed(
    gameplay: &Gameplay,
    layer: &ChunkLayer,
    entry: &PlayerQueryItem,
    event: &InteractBlockEvent,
) -> Option<(u16, BlockPos)> {
    entry.player.alive()?;
    let slot = match event.hand {
        Hand::Main => entry.held.slot(),
        Hand::Off => items::OFF_HAND,
    };
    let sneaking = entry.entity_flags.sneaking();
    let against = layer.block(event.position)?.state;
    let empty = entry.inventory.slot(entry.held.slot()).is_empty();
    let eye = physics::eye(entry.position.0, sneaking);
    let reach = gameplay.combat.block_reach;
    let usable = !entry.inventory.slot(slot).is_empty()
        && !against.is_air()
        && !super::chests::opens(against, sneaking, empty)
        && eye.distance_squared(arena::center(event.position)) <= reach * reach;
    usable.then(|| (slot, event.position.get_in_direction(event.face)))
}

/// Undoes what a client predicted when it used an item on a block.
pub fn correct(entry: &mut PlayerQueryItem, layer: &ChunkLayer, pos: BlockPos) {
    if let Some(block) = layer.block(pos) {
        entry.client.write_packet(&BlockUpdateS2c {
            position: pos,
            block_id: block.state,
        });
    }
    entry.inventory.changed = u64::MAX;
}

fn pour(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut matches: Query<(&Match, &mut ChunkLayer), Without<Despawned>>,
    mut events: EventReader<InteractBlockEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let id = entry.layer.0;
        let Ok((game, mut layer)) = matches.get_mut(id) else {
            continue;
        };
        let Some((slot, pos)) = aimed(&gameplay, &layer, &entry, event) else {
            continue;
        };
        if entry.inventory.slot(slot).item != ItemKind::WaterBucket {
            continue;
        }
        let free = layer.block(pos).is_some_and(|block| block.state.is_air());
        if game.playing() && free && !blocks::is_protected(game, pos) {
            let state = BlockState::WATER;
            layer.set_block(pos, state);
            let until = server.current_tick() + gameplay.items.water_ticks;
            commands.spawn((Fading { pos, state, until }, MatchScoped(id)));
            take_one(&mut entry, slot);
        } else {
            correct(&mut entry, &layer, pos);
        }
    }
}

fn soak(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut placed: EventReader<BlockPlaced>,
    mut layers: Query<&mut ChunkLayer, Without<Despawned>>,
    fading: Query<(Entity, &Fading, &MatchScoped), Without<Despawned>>,
) {
    let tick = server.current_tick();
    let sponges: Vec<_> = placed
        .read()
        .filter(|event| event.block == BlockState::SPONGE)
        .collect();
    for (entity, block, scope) in &fading {
        let soaked = sponges.iter().any(|sponge| {
            let near = |a: i32, b: i32| (a - b).abs() <= gameplay.items.sponge_reach;
            sponge.id == scope.0
                && near(sponge.pos.x, block.pos.x)
                && near(sponge.pos.y, block.pos.y)
                && near(sponge.pos.z, block.pos.z)
        });
        if !soaked && tick < block.until {
            continue;
        }
        if let Ok(mut layer) = layers.get_mut(scope.0) {
            // Someone may have built into the water since.
            if layer
                .block(block.pos)
                .is_some_and(|there| there.state == block.state)
            {
                layer.set_block(block.pos, BlockState::AIR);
            }
        }
        commands.entity(entity).insert(Despawned);
    }
}

/// Water breaks a fall.
fn splash(
    layers: Query<&ChunkLayer, Without<Despawned>>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    for mut entry in &mut clients {
        if entry.player.alive().is_none() {
            continue;
        }
        let Ok(layer) = layers.get(entry.layer.0) else {
            continue;
        };
        let feet = entry.position.0.floor().as_ivec3();
        let pos = BlockPos::new(feet.x, feet.y, feet.z);
        let wet = layer
            .block(pos)
            .is_some_and(|block| block.state.to_kind() == BlockKind::Water);
        if wet {
            let y = entry.position.0.y;
            entry.player.restart_fall(y);
        }
    }
}

/// The menu of a tracker: a button for each enemy team.
pub fn tracker_menu(game: &Match, team: usize) -> Vec<ItemStack> {
    let mut slots = vec![ItemStack::EMPTY; 9];
    for base in &game.map.bases {
        let enemy = base.index != team && !game.teams[base.index].eliminated;
        if let Some(slot) = slots.get_mut(base.index).filter(|_| enemy) {
            let name = format!("Track {}", base.name());
            *slot = shop::button(base.wool().0, &name, "white");
        }
    }
    slots
}

/// Opens the menu of a tracker that is used.
fn use_tracker(
    mut commands: Commands,
    matches: Query<&Match, Without<Despawned>>,
    mut packets: EventReader<PacketEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    for event in packets.read() {
        let Some(used) = event.decode::<PlayerInteractItemC2s>() else {
            continue;
        };
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let slot = match used.hand {
            Hand::Main => entry.held.slot(),
            Hand::Off => items::OFF_HAND,
        };
        let stack = entry.inventory.slot(slot);
        if stack.is_empty() || items::tag(stack) != Some("compass") {
            continue;
        }
        let Some(seat) = entry.player.alive() else {
            continue;
        };
        if !matches.get(seat.id).is_ok_and(Match::playing) {
            continue;
        }
        let mut inventory = Inventory::with_title(InventoryKind::Generic9x1, "Player Tracker");
        inventory.readonly = true;
        let menu = Menu {
            player: event.client,
            page: Page::Tracker,
        };
        let window = commands.spawn((inventory, menu, MatchScoped(seat.id))).id();
        shop::open(&mut commands, event.client, &mut entry, window);
    }
}

/// Shows the way to the nearest player of the tracked team, while the tracker
/// is carried.
fn follow(
    mut commands: Commands,
    texts: Res<Texts>,
    server: Res<Server>,
    mut clients: Query<(Entity, &mut Client, &Inventory, &Position, &Tracking)>,
    players: Query<(&super::player::Player, &Position), Without<Despawned>>,
) {
    if server.current_tick() % 10 != 0 {
        return;
    }
    for (entity, mut client, inventory, position, tracking) in &mut clients {
        let carried = inventory
            .slots()
            .any(|stack| !stack.is_empty() && items::tag(stack) == Some("compass"));
        let seat = players
            .get(entity)
            .ok()
            .and_then(|(player, _)| player.alive());
        let Some(seat) = seat.filter(|_| carried) else {
            commands.entity(entity).remove::<Tracking>();
            continue;
        };
        let nearest = players
            .iter()
            .filter(|(player, _)| {
                player
                    .alive()
                    .is_some_and(|other| other.id == seat.id && other.team == tracking.0)
            })
            .map(|(_, other)| other.0)
            .min_by(|a, b| {
                let [a, b] = [a, b].map(|point| point.distance_squared(position.0));
                a.total_cmp(&b)
            });
        let Some(target) = nearest else {
            client.set_action_bar(texts.say(Say::HotbarTrackedNobody, &[]));
            continue;
        };
        let block = target.floor().as_ivec3();
        client.write_packet(&PlayerSpawnPositionS2c {
            position: BlockPos::new(block.x, block.y, block.z),
            angle: 0.0,
        });
        let distance = target.distance(position.0);
        let distance = format!("{distance:.0}");
        client.set_action_bar(texts.say(Say::HotbarTrackedTeam, &[("distance", &distance)]));
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (inputs, use_tracker).in_set(GameSet::Input))
        .add_systems(Update, (consume, pour, splash).in_set(GameSet::Act))
        .add_systems(Update, (soak, follow).in_set(GameSet::Simulate));
}

#[cfg(test)]
mod tests;
