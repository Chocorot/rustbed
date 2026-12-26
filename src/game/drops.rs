//! Items on the ground: thrown along the look, falling, sliding and coming to
//! rest as in vanilla, joining into stacks, picked up and disappearing.
//!
//! Clients simulate falling items themselves, so a thrown one is sent its speed
//! when it starts, hits a wall or stops, and its position only now and then.
//! One at rest costs one block lookup twice a second.

use std::collections::{HashMap, HashSet};

use valence::entity::item::{self, ItemEntityBundle};
use valence::entity::{entity, EntityId, OnGround, Velocity};
use valence::event_loop::PacketEvent;
use valence::inventory::DropItemStackEvent;
use valence::math::Aabb;
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::ClickMode;
use valence::protocol::packets::play::{ClickSlotC2s, CloseHandledScreenC2s};

use super::chests::Vetoed;
use super::matches::{Match, MatchId};
use super::motion::Trail;
use super::player::{PlayerQuery, PlayerQueryItem};
use super::signals::ItemPickedUp;
use super::{items, physics, GameSet};
use crate::config::Gameplay;

#[derive(Component)]
pub struct Drop {
    pub id: MatchId,
    /// The tick from which it can be picked up.
    pub ready: i64,
    /// The generator that made it. Teammates share what it made, and it does
    /// not disappear.
    pub site: Option<BlockPos>,
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DropSystems;

/// How often the position of a moving item is sent, in ticks.
const SEND_EVERY: i64 = 10;
/// How often items join, and a resting one looks whether it still rests.
const LOOK_EVERY: i64 = 10;
const SIZE: f64 = 0.25;

/// The motion of an item.
#[derive(Component, Clone, Copy)]
pub struct Loose {
    /// Where the item is. `Position` is what the clients were last told.
    pub position: DVec3,
    /// Blocks per tick.
    pub velocity: DVec3,
    pub resting: bool,
}

fn bundle(id: MatchId, position: DVec3, stack: ItemStack) -> ItemEntityBundle {
    ItemEntityBundle {
        item_stack: item::Stack(stack),
        position: Position::new(position),
        layer: EntityLayerId(id),
        entity_no_gravity: entity::NoGravity(true),
        ..Default::default()
    }
}

/// Drops an item into the world of a match.
pub fn spawn(commands: &mut Commands, id: MatchId, position: DVec3, stack: ItemStack, ready: i64) {
    toss(commands, id, position, DVec3::ZERO, stack, ready);
}

/// Drops what a generator made.
pub fn generate(
    commands: &mut Commands,
    id: MatchId,
    site: BlockPos,
    position: DVec3,
    stack: ItemStack,
    ready: i64,
) {
    let site = Some(site);
    let drop = Drop { id, ready, site };
    release(commands, drop, position, DVec3::ZERO, stack);
}

/// Puts a moving item into the world, with a speed in blocks per tick.
pub fn toss(
    commands: &mut Commands,
    id: MatchId,
    position: DVec3,
    velocity: DVec3,
    stack: ItemStack,
    ready: i64,
) {
    let site = None;
    release(
        commands,
        Drop { id, ready, site },
        position,
        velocity,
        stack,
    );
}

fn release(
    commands: &mut Commands,
    drop: Drop,
    position: DVec3,
    velocity: DVec3,
    stack: ItemStack,
) {
    let mut bundle = bundle(drop.id, position, stack);
    bundle.entity_no_gravity = entity::NoGravity(false);
    bundle.velocity = Velocity((velocity * 20.0).as_vec3());
    commands.spawn((
        bundle,
        drop,
        Loose {
            position,
            velocity,
            resting: false,
        },
    ));
}

fn space(position: DVec3) -> Aabb {
    Aabb::from_bottom_size(position, DVec3::splat(SIZE))
}

/// How much of its speed a sliding item keeps on this block.
fn slipperiness(state: BlockState) -> f64 {
    match state.to_kind() {
        BlockKind::Ice | BlockKind::PackedIce | BlockKind::FrostedIce => 0.98,
        BlockKind::BlueIce => 0.989,
        BlockKind::SlimeBlock => 0.8,
        _ => 0.6,
    }
}

/// One tick of an item in the air, in water or on the ground, by the 1.8 rules.
/// Says whether a block stopped it in some direction, and whether it lies on
/// the ground.
pub fn advance(
    world: &impl physics::Solids,
    loose: &mut Loose,
    gameplay: &Gameplay,
) -> (bool, bool) {
    let rules = &gameplay.projectiles;
    let wet = physics::in_water(world, loose.position);
    if wet {
        // Water holds it back and lifts it slowly.
        loose.velocity *= 0.8;
        loose.velocity.y += 0.01;
    } else {
        loose.velocity.y -= rules.item_gravity;
    }
    let motion = physics::collide(world, space(loose.position), loose.velocity);
    loose.position += motion.offset;
    let ground = motion.hit[1] && loose.velocity.y < 0.0;
    let mut slide = rules.item_drag;
    if ground {
        let under = physics::cell(loose.position - DVec3::Y * 0.05);
        slide *= world.state(under).map_or(0.6, slipperiness);
    }
    for axis in [0, 2] {
        if motion.hit[axis] {
            loose.velocity[axis] = 0.0;
        }
        loose.velocity[axis] *= slide;
    }
    loose.velocity.y *= rules.item_drag;
    if motion.hit[1] {
        loose.velocity.y *= if ground { -0.5 } else { 0.0 };
    }
    let still = loose.velocity.x.abs() < 0.005
        && loose.velocity.z.abs() < 0.005
        && loose.velocity.y.abs() < 0.05;
    if ground && still {
        loose.velocity = DVec3::ZERO;
        loose.resting = true;
    }
    (motion.hit[0] || motion.hit[2], ground)
}

type Moving<'a> = (
    Entity,
    &'a Drop,
    &'a mut Loose,
    &'a mut Position,
    &'a mut Velocity,
    &'a mut OnGround,
);

/// Moves what was thrown. Items that fall out of the world are gone.
fn fall(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<(&Match, &ChunkLayer), Without<Despawned>>,
    mut drops: Query<Moving, Without<Despawned>>,
) {
    let tick = server.current_tick();
    for (entity, drop, mut loose, mut position, mut velocity, mut on_ground) in &mut drops {
        // Spread the checks of resting items over the ticks.
        let due = (tick + i64::from(entity.index())) % LOOK_EVERY == 0;
        if loose.resting && !due {
            continue;
        }
        let Ok((game, chunk)) = matches.get(drop.id) else {
            continue;
        };
        if loose.resting {
            let below = physics::collide(chunk, space(loose.position), DVec3::NEG_Y * 0.05);
            if below.hit[1] {
                continue;
            }
            loose.resting = false;
        }
        let (stopped, ground) = advance(chunk, &mut loose, &gameplay);
        if loose.position.y < game.map.void_height {
            commands.entity(entity).insert(Despawned);
            continue;
        }
        if on_ground.0 != ground {
            on_ground.0 = ground;
        }
        let tell = loose.resting || stopped;
        if tell {
            velocity.0 = (loose.velocity * 20.0).as_vec3();
        }
        if tell || (tick + i64::from(entity.index())) % SEND_EVERY == 0 {
            position.0 = loose.position;
        }
    }
}

type Mergeable<'a> = (
    Entity,
    &'a mut Drop,
    &'a Loose,
    &'a mut item::Stack,
    &'a Position,
);

/// Joins resting stacks of the same item that lie together.
fn merge(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut drops: Query<Mergeable, Without<Despawned>>,
) {
    let radius = gameplay.rounds.merge_radius;
    let tick = server.current_tick();
    if tick % LOOK_EVERY != 0 || radius <= 0.0 {
        return;
    }
    type Pile = (MatchId, BlockPos, ItemKind, Option<BlockPos>);
    let mut piles: HashMap<Pile, Vec<Entity>> = HashMap::new();
    let mut joins = Vec::new();
    for (entity, drop, loose, stack, _) in &drops {
        // A new item would make a generator's pile wait again.
        let waits = drop.site.is_some() && tick < drop.ready;
        if !loose.resting || waits {
            continue;
        }
        // What was thrown at a generator is not shared as if it had made it.
        let place = physics::cell(loose.position);
        let key = (drop.id, place, stack.0.item, drop.site);
        piles.entry(key).or_default().push(entity);
    }
    for pile in piles.into_values().filter(|pile| pile.len() > 1) {
        joins.push(pile);
    }
    for pile in joins {
        let mut into = pile[0];
        for &from in &pile[1..] {
            let Ok([mut a, mut b]) = drops.get_many_mut([into, from]) else {
                continue;
            };
            let total = i32::from(a.3 .0.count) + i32::from(b.3 .0.count);
            let near = a.2.position.distance(b.2.position) <= radius;
            let same = a.3 .0.nbt == b.3 .0.nbt;
            if near && same && total <= i32::from(a.3 .0.item.max_stack()) {
                a.3 .0.count = total as i8;
                a.1.ready = a.1.ready.max(b.1.ready);
                b.3 .0.count = 0;
                commands.entity(from).insert(Despawned);
            } else {
                into = from;
            }
        }
    }
}

#[derive(bevy_ecs::system::SystemParam)]
pub struct Thrower<'w, 's> {
    commands: Commands<'w, 's>,
    server: Res<'w, Server>,
    gameplay: Res<'w, Gameplay>,
    trails: Query<'w, 's, &'static Trail>,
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
        } else {
            let rules = &self.gameplay.projectiles;
            let look = entry.look.vec().as_dvec3();
            // The one who throws is the entity of the inventory, so that the
            // item carries on as they were moving.
            let own = self
                .trails
                .get(entry.entity)
                .map_or(DVec3::ZERO, Trail::velocity);
            let carried = DVec3::new(own.x, if entry.ground.0 { 0.0 } else { own.y }, own.z);
            let velocity = look * rules.item_speed + DVec3::Y * rules.item_up + carried;
            let eye = physics::eye(entry.position.0, entry.entity_flags.sneaking());
            let until = self.server.current_tick() + self.gameplay.rounds.pickup_delay_ticks;
            toss(
                &mut self.commands,
                seat.id,
                eye - DVec3::Y * 0.3,
                velocity,
                stack,
                until,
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

type Clients<'w, 's> = Query<'w, 's, (Entity, PlayerQuery), (Without<Despawned>, Without<Drop>)>;

/// Teammates who stand at a generator with the one who picked up from it.
fn sharers(clients: &Clients, taker: Entity, at: DVec3, radius: f64) -> Vec<Entity> {
    let Some(seat) = clients.get(taker).ok().and_then(|(_, t)| t.player.alive()) else {
        return Vec::new();
    };
    clients
        .iter()
        .filter(|(entity, other)| {
            *entity != taker
                && other.player.alive() == Some(seat)
                && other.position.0.distance_squared(at) <= radius * radius
        })
        .map(|(entity, _)| entity)
        .collect()
}

type Lying<'a> = (
    Entity,
    &'a EntityId,
    &'a Drop,
    &'a Position,
    Option<&'a Loose>,
    &'a mut item::Stack,
);

fn pick_up(
    mut commands: Commands,
    matches: Query<&Match, Without<Despawned>>,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut clients: Clients,
    mut drops: Query<Lying, Without<Despawned>>,
    mut picked: EventWriter<ItemPickedUp>,
) {
    let tick = server.current_tick();
    let lifetime = gameplay.rounds.item_lifetime_ticks;
    for (entity, id, drop, position, loose, mut stack) in &mut drops {
        if drop.site.is_none() && tick >= drop.ready.saturating_add(lifetime) {
            commands.entity(entity).insert(Despawned);
            continue;
        }
        if stack.0.count <= 0
            || !matches.get(drop.id).is_ok_and(Match::playing)
            || tick < drop.ready
        {
            continue;
        }
        let at = loose.map_or(position.0, |loose| loose.position);
        let (item, count) = (stack.0.item, stack.0.count);
        let mut taker = None;
        for (player, mut entry) in &mut clients {
            if entry.player.alive().is_none_or(|seat| seat.id != drop.id)
                || entry.position.0.distance_squared(at) > 2.25
            {
                continue;
            }
            let left = items::store_stack(&mut entry.inventory, &stack.0);
            if left == count {
                continue;
            }
            picked.send(ItemPickedUp {
                id: drop.id,
                player,
                dropped: *id,
                item,
                count: count - left,
                partial: left > 0,
            });
            taker = Some((player, count - left));
            if left == 0 {
                commands.entity(entity).insert(Despawned);
            } else {
                stack.0.count = left;
            }
            break;
        }
        // What a generator made is for all who wait at it.
        let radius = gameplay.rounds.split_radius;
        let Some((taker, amount)) = taker.filter(|_| drop.site.is_some() && radius > 0.0) else {
            continue;
        };
        for player in sharers(&clients, taker, at, radius) {
            let Ok((_, mut entry)) = clients.get_mut(player) else {
                continue;
            };
            let left = items::store(&mut entry.inventory, item, amount);
            if left < amount {
                picked.send(ItemPickedUp {
                    id: drop.id,
                    player,
                    dropped: *id,
                    item,
                    count: amount - left,
                    // The item itself flies to the one who took it.
                    partial: true,
                });
            }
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
        // A later click may have put something else on the cursor. Then all of
        // it is dropped, as Valence has it.
        if event.from_slot.is_none()
            && single.contains(&event.client)
            && stack.count > 1
            && entry.cursor.0.is_empty()
        {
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
        (close, fall, merge, pick_up, throw)
            .chain()
            .in_set(DropSystems)
            .in_set(GameSet::Simulate),
    );
}

#[cfg(test)]
mod tests;
