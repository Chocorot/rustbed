//! Items lying on the ground: throwing, picking up and disappearing.

use std::collections::HashSet;

use valence::entity::item::{self, ItemEntityBundle};
use valence::entity::EntityId;
use valence::event_loop::PacketEvent;
use valence::inventory::DropItemStackEvent;
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::ClickMode;
use valence::protocol::packets::play::{ClickSlotC2s, CloseHandledScreenC2s};

use super::blocks::is_replaceable;
use super::chests::Vetoed;
use super::matches::{Match, MatchId};
use super::player::{PlayerQuery, PlayerQueryItem};
use super::signals::ItemPickedUp;
use super::{items, GameSet};
use crate::config::Gameplay;

#[derive(Component)]
pub struct Drop {
    pub id: MatchId,
    /// When a thrown item can be picked up. Generated ones have no delay.
    pub thrown_until: Option<i64>,
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DropSystems;

/// Puts an item into the world of a match.
pub fn spawn(
    commands: &mut Commands,
    id: MatchId,
    position: DVec3,
    stack: ItemStack,
    thrown_until: Option<i64>,
) {
    commands.spawn((
        ItemEntityBundle {
            item_stack: item::Stack(stack),
            position: Position::new(position),
            layer: EntityLayerId(id),
            entity_no_gravity: valence::entity::entity::NoGravity(true),
            ..Default::default()
        },
        Drop { id, thrown_until },
    ));
}

/// Where a thrown item lands: ahead of the player, but not in a wall.
fn landing(chunk: &ChunkLayer, position: DVec3, yaw: f32) -> DVec3 {
    let yaw = f64::from(yaw).to_radians();
    let step = DVec3::new(-yaw.sin(), 0.0, yaw.cos()) * 0.25;
    let start = position + DVec3::Y * 0.2;
    let free = (1..=8).take_while(|&steps| {
        // Look a little further, because an item has a width.
        let point = start + step * f64::from(steps + 1);
        let cell = point.floor().as_ivec3();
        chunk
            .block([cell.x, cell.y, cell.z])
            .is_some_and(|block| is_replaceable(block.state))
    });
    start + step * free.count() as f64
}

#[derive(bevy_ecs::system::SystemParam)]
pub struct Thrower<'w, 's> {
    commands: Commands<'w, 's>,
    server: Res<'w, Server>,
    gameplay: Res<'w, Gameplay>,
    chunks: Query<'w, 's, &'static ChunkLayer>,
}

impl Thrower<'_, '_> {
    /// Drops what a player threw, or has no room for. The shield goes back to
    /// the offhand, because a player cannot block without it.
    pub fn throw(&mut self, entry: &mut PlayerQueryItem, stack: ItemStack) {
        let Some(seat) = entry.player.alive().filter(|_| !stack.is_empty()) else {
            return;
        };
        if items::bound(&stack) {
            return; // Gear is not left lying; `items` gives it back.
        }
        if stack.item == ItemKind::Shield {
            let slot = std::iter::once(items::OFF_HAND)
                .chain(items::storage())
                .find(|&slot| entry.inventory.slot(slot).is_empty());
            if let Some(slot) = slot {
                entry.inventory.set_slot(slot, stack);
            }
        } else if let Ok(chunk) = self.chunks.get(entry.layer.0) {
            let until = self.server.current_tick() + self.gameplay.rounds.pickup_delay_ticks;
            spawn(
                &mut self.commands,
                seat.id,
                landing(chunk, entry.position.0, entry.look.yaw),
                stack,
                Some(until),
            );
        }
    }
}

/// Puts back what the player still carries or left in the crafting slots when
/// a window closes. Valence keeps it there, where the client no longer shows it.
fn close(
    mut thrower: Thrower,
    mut packets: EventReader<PacketEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    for event in packets.read() {
        if event.decode::<CloseHandledScreenC2s>().is_none() {
            continue;
        }
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let mut loose = Vec::new();
        if !entry.cursor.0.is_empty() {
            loose.push(std::mem::replace(&mut entry.cursor.0, ItemStack::EMPTY));
        }
        for slot in 1..=4 {
            loose.push(entry.inventory.replace_slot(slot, ItemStack::EMPTY));
        }
        for mut stack in loose {
            if stack.is_empty() {
                continue;
            }
            if stack.item != ItemKind::Shield {
                stack.count = items::store_stack(&mut entry.inventory, &stack);
            }
            thrower.throw(&mut entry, stack);
        }
    }
}

fn pick_up(
    mut commands: Commands,
    matches: Query<&Match, Without<Despawned>>,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut clients: Query<(Entity, PlayerQuery), (Without<Despawned>, Without<Drop>)>,
    mut drops: Query<(Entity, &EntityId, &Drop, &Position, &mut item::Stack), Without<Despawned>>,
    mut picked: EventWriter<ItemPickedUp>,
) {
    let tick = server.current_tick();
    let lifetime = gameplay.rounds.item_lifetime_ticks;
    for (entity, id, drop, pos, mut stack) in &mut drops {
        if drop.thrown_until.is_some_and(|end| tick >= end + lifetime) {
            commands.entity(entity).insert(Despawned);
            continue;
        }
        if !matches.get(drop.id).is_ok_and(Match::playing)
            || drop.thrown_until.is_some_and(|end| tick < end)
        {
            continue;
        }
        for (player, mut entry) in &mut clients {
            if entry.player.alive().is_none_or(|seat| seat.id != drop.id)
                || entry.position.0.distance_squared(pos.0) > 2.25
            {
                continue;
            }
            let count = stack.0.count;
            let left = items::store_stack(&mut entry.inventory, &stack.0);
            if left == count {
                continue;
            }
            picked.send(ItemPickedUp {
                id: drop.id,
                player,
                dropped: *id,
                item: stack.0.item,
                count: count - left,
                partial: left > 0,
            });
            if left == 0 {
                commands.entity(entity).insert(Despawned);
                break;
            }
            stack.0.count = left;
        }
    }
}

fn throw(
    mut thrower: Thrower,
    vetoed: Res<Vetoed>,
    mut events: EventReader<DropItemStackEvent>,
    mut packets: EventReader<PacketEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    // Valence drops the whole carried stack for a right click outside the
    // window, which should drop one item.
    let single: HashSet<_> = packets
        .read()
        .filter(|event| {
            event.decode::<ClickSlotC2s>().is_some_and(|click| {
                click.slot_idx == -999 && click.mode == ClickMode::Click && click.button == 1
            })
        })
        .map(|event| event.client)
        .collect();
    for (event, id) in events.read_with_id() {
        if vetoed.0.contains(&id) {
            continue;
        }
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let mut stack = event.stack.clone();
        if event.from_slot.is_none() && single.contains(&event.client) && stack.count > 1 {
            entry.cursor.0 = stack.clone().with_count(stack.count - 1);
            stack.count = 1;
        }
        // Valence does not send a slot that the client changed, but some
        // releases wait for that before they show the item as gone.
        entry.inventory.changed = u64::MAX;
        thrower.throw(&mut entry, stack);
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (close, pick_up, throw)
            .chain()
            .in_set(DropSystems)
            .in_set(GameSet::Simulate),
    );
}

#[cfg(test)]
mod tests;
