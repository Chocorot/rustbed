//! Team chests and ender chests, and the guard over window clicks.
//!
//! A chest is an entity that holds the true contents. Every player who looks
//! into it gets a window entity of their own with a copy, because Valence tells
//! only one viewer of a shared inventory about a change. After each round of
//! packets the guard takes one viewer's change over into the chest, copies it to
//! the others, and takes back any click that would make, lose or turn items into
//! others: a second viewer's click on what the first one moved, or a click that
//! was worked out from what a window no longer holds.

use std::collections::HashSet;

use rustgate_sdk::link::marks::chest_title;
use valence::event_loop::{EventLoopPostUpdate, EventLoopUpdate};
use valence::interact_block::InteractBlockEvent;
use valence::inventory::{ClickSlotEvent, DropItemStackEvent, InventoryKind, OpenInventory};
use valence::prelude::bevy_ecs::event::{EventId, ManualEventReader};
use valence::prelude::*;
use valence::protocol::packets::play::BlockEventS2c;
use valence::protocol::{BlockKind, WritePacket};

use super::commands::Reply;
use super::format;
use super::items;
use super::matches::{Match, MatchId, MatchScoped};
use super::player::{Life, Player, PlayerQuery};
use super::shop;
use super::signals::{ChestClosed, ChestLocked, ChestOpened, PlayerRejoined};
use super::{physics, GameSet};
use crate::arena;
use crate::config::{Gameplay, Say, Texts};

const SIZE: u16 = 27;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Team(usize),
    /// An ender chest belongs to a player, whichever one they open.
    Player(Entity),
}

/// What a chest really holds.
#[derive(Component)]
pub struct Chest {
    pub owner: Owner,
    pub slots: Vec<ItemStack>,
}

/// One player's window into a chest.
#[derive(Component)]
pub struct View {
    chest: Entity,
    player: Entity,
    pos: BlockPos,
    ender: bool,
    /// The contents that the window last showed.
    base: Vec<ItemStack>,
}

/// What a player held before the clicks of this round.
#[derive(Component)]
pub struct Held {
    slots: Vec<ItemStack>,
    cursor: ItemStack,
}

/// Drops of clicks that were taken back, which must not happen.
#[derive(Resource, Default)]
pub struct Vetoed(pub HashSet<EventId<DropItemStackEvent>>);

fn kind(ender: bool) -> (BlockKind, BlockState) {
    if ender {
        (BlockKind::EnderChest, BlockState::ENDER_CHEST)
    } else {
        (BlockKind::Chest, BlockState::CHEST)
    }
}

/// Whether a right click on this block opens it, so that nothing is placed.
pub fn opens(state: BlockState, sneaking: bool, empty_hand: bool) -> bool {
    let chest = matches!(state.to_kind(), BlockKind::Chest | BlockKind::EnderChest);
    chest && (!sneaking || empty_hand)
}

/// Stands a chest at each place that a map marks and does not fill itself. The
/// team chests are there from the start, because two teammates may be the first
/// to use theirs in the same tick.
fn build(
    mut commands: Commands,
    mut matches: Query<(Entity, &mut Match, &mut ChunkLayer), Added<Match>>,
) {
    for (id, mut game, mut layer) in &mut matches {
        let map = game.map.clone();
        for base in &map.bases {
            let chest = Chest {
                owner: Owner::Team(base.index),
                slots: vec![ItemStack::EMPTY; SIZE.into()],
            };
            commands.spawn((chest, MatchScoped(id)));
            for (pos, ender) in [(base.team_chest, false), (base.ender_chest, true)] {
                if map.blocks.get(pos) == BlockState::AIR {
                    game.set_block(&mut layer, pos, kind(ender).1);
                }
            }
        }
    }
}

/// The chest at a position that a player may use: whose it is and whether it is
/// an ender chest. `Err` for the chest of an enemy team that is not out.
fn at(
    game: &Match,
    pos: BlockPos,
    player: Entity,
    team: usize,
) -> Option<Result<(Owner, bool), usize>> {
    game.map.bases.iter().find_map(|base| {
        if base.ender_chest == pos {
            Some(Ok((Owner::Player(player), true)))
        } else if base.team_chest != pos {
            None
        } else if base.index == team || game.teams[base.index].eliminated {
            Some(Ok((Owner::Team(base.index), false)))
        } else {
            Some(Err(base.index))
        }
    })
}

fn in_reach(gameplay: &Gameplay, eye: DVec3, pos: BlockPos, spare: f64) -> bool {
    let reach = gameplay.combat.block_reach + spare;
    eye.distance_squared(arena::center(pos)) <= reach * reach
}

fn find(
    chests: &Query<(Entity, &mut Chest, &MatchScoped)>,
    id: MatchId,
    owner: Owner,
) -> Option<Entity> {
    let mut all = chests.iter();
    all.find(|(_, chest, scope)| scope.0 == id && chest.owner == owner)
        .map(|(entity, ..)| entity)
}

/// Sends the lid and sound of a chest to everyone in the match.
fn lid(
    clients: &mut Query<(&mut Client, &Player)>,
    id: MatchId,
    pos: BlockPos,
    ender: bool,
    viewers: usize,
) {
    let packet = BlockEventS2c {
        position: pos,
        action_id: 1,
        action_parameter: viewers.min(255) as u8,
        block_type: kind(ender).0,
    };
    for (mut client, player) in clients {
        if player.match_id == Some(id) {
            client.write_packet(&packet);
        }
    }
}

/// Right clicks open chests; punching one puts all resources in.
#[allow(clippy::too_many_arguments)] // What opening a chest touches.
fn use_chests(
    mut commands: Commands,
    texts: Res<Texts>,
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    mut opened: EventReader<InteractBlockEvent>,
    mut punched: EventReader<DiggingEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut chests: Query<(Entity, &mut Chest, &MatchScoped)>,
    mut replies: EventWriter<Reply>,
    mut signals: EventWriter<ChestOpened>,
    mut closed: EventWriter<ChestClosed>,
    mut locked: EventWriter<ChestLocked>,
) {
    let clicks = opened.read().filter(|event| event.hand == Hand::Main);
    let clicks = clicks.map(|event| (event.client, event.position, false));
    let punches = punched
        .read()
        .filter(|event| event.state == DiggingState::Start);
    let punches = punches.map(|event| (event.client, event.position, true));
    let listed = &gameplay.items.stored_by_punch;
    // Gear that belongs to its player stays with them.
    let stored_by_punch = |stack: &ItemStack| {
        !stack.is_empty()
            && !items::bound(stack)
            && listed.iter().any(|name| name == stack.item.to_str())
    };
    for (player, pos, punch) in clicks.chain(punches) {
        let Ok(mut entry) = clients.get_mut(player) else {
            continue;
        };
        let Some(seat) = entry.player.alive() else {
            continue;
        };
        let Some(game) = matches.get(seat.id).ok().filter(|game| game.playing()) else {
            continue;
        };
        let Some(found) = at(game, pos, player, seat.team) else {
            continue;
        };
        let sneaking = entry.entity_flags.sneaking();
        let eye = physics::eye(entry.position.0, sneaking);
        let slot = entry.held.slot();
        let held = entry.inventory.slot(slot).clone();
        if !in_reach(&gameplay, eye, pos, 0.0)
            || (!punch && sneaking && !held.is_empty())
            || (punch && !items::storage().any(|slot| stored_by_punch(entry.inventory.slot(slot))))
        {
            continue;
        }
        let (owner, ender) = match found {
            Ok(found) => found,
            Err(team) => {
                let team = format::team(game.base(team).color);
                let text = texts.say(Say::MsgChestLocked, &[("team", &team)]);
                replies.send(Reply::to_player(player, text));
                locked.send(ChestLocked { player });
                continue;
            }
        };
        let chest = find(&chests, seat.id, owner);
        let mut slots = chest.and_then(|chest| chests.get(chest).ok()).map_or_else(
            || vec![ItemStack::EMPTY; SIZE.into()],
            |(_, chest, _)| chest.slots.clone(),
        );
        if punch {
            let mut stored = false;
            for slot in items::storage() {
                let stack = entry.inventory.slot(slot).clone();
                if !stored_by_punch(&stack) {
                    continue;
                }
                let left = deposit(&mut slots, &stack);
                if left < stack.count {
                    stored = true;
                    let rest = if left == 0 {
                        ItemStack::EMPTY
                    } else {
                        stack.with_count(left)
                    };
                    entry.inventory.set_slot(slot, rest);
                }
            }
            if !stored {
                continue;
            }
            items::resend(&mut entry.inventory, false);
        }
        let chest = match chest {
            Some(entity) => {
                if let Ok((_, mut chest, _)) = chests.get_mut(entity) {
                    chest.slots.clone_from(&slots);
                }
                entity
            }
            None => {
                let new = Chest {
                    owner,
                    slots: slots.clone(),
                };
                commands.spawn((new, MatchScoped(seat.id))).id()
            }
        };
        if punch {
            let id = seat.id;
            closed.send(ChestClosed { id, pos, ender });
            continue;
        }
        let title = if ender { "Ender Chest" } else { "Team Chest" };
        let title = chest_title(title);
        let mut window = Inventory::with_title(InventoryKind::Generic9x3, title);
        for (index, stack) in (0..).zip(&slots) {
            window.set_slot(index, stack.clone());
        }
        let view = View {
            chest,
            player,
            pos,
            ender,
            base: slots,
        };
        let window = commands.spawn((window, view, MatchScoped(seat.id))).id();
        shop::open(&mut commands, player, &mut entry, window);
        signals.send(ChestOpened {
            id: seat.id,
            player,
            pos,
            ender,
        });
    }
}

/// The ender chest of someone who left is theirs again.
fn hand_back(mut rejoined: EventReader<PlayerRejoined>, mut chests: Query<&mut Chest>) {
    for event in rejoined.read() {
        for mut chest in &mut chests {
            if chest.owner == Owner::Player(event.old) {
                chest.owner = Owner::Player(event.player);
            }
        }
    }
}

/// Puts a stack into a chest, onto stacks like it first. Returns what is left.
fn deposit(slots: &mut [ItemStack], stack: &ItemStack) -> i8 {
    let mut left = stack.count;
    let max = stack.item.max_stack();
    for empty in [false, true] {
        for slot in slots.iter_mut() {
            let fits = if empty {
                slot.is_empty()
            } else {
                !slot.is_empty() && slot.item == stack.item && slot.nbt == stack.nbt
            };
            let amount = (max - slot.count.max(0)).min(left);
            if fits && amount > 0 {
                *slot = stack.clone().with_count(slot.count.max(0) + amount);
                left -= amount;
            }
        }
    }
    left
}

/// Whether two sets of stacks hold the same items in the same numbers.
pub fn same_items<'a>(
    before: impl IntoIterator<Item = &'a ItemStack>,
    after: impl IntoIterator<Item = &'a ItemStack>,
) -> bool {
    let mut totals: Vec<(&ItemStack, i32)> = Vec::new();
    let signed = before.into_iter().map(|stack| (stack, 1));
    let signed = signed.chain(after.into_iter().map(|stack| (stack, -1)));
    for (stack, sign) in signed.filter(|(stack, _)| !stack.is_empty()) {
        let amount = sign * i32::from(stack.count);
        let known = totals
            .iter_mut()
            .find(|(other, _)| other.item == stack.item && other.nbt == stack.nbt);
        match known {
            Some((_, total)) => *total += amount,
            None => totals.push((stack, amount)),
        }
    }
    totals.iter().all(|&(_, total)| total == 0)
}

fn slots_of(inventory: &Inventory) -> Vec<ItemStack> {
    inventory.slots().cloned().collect()
}

type ChangedHands = Or<(Changed<Inventory>, Changed<CursorItem>)>;

type Seen = (
    Entity,
    &'static Inventory,
    &'static CursorItem,
    Option<&'static mut Held>,
);

type Holder = (
    &'static Player,
    &'static Position,
    Option<&'static OpenInventory>,
    &'static mut Inventory,
    &'static mut CursorItem,
);

/// Remembers what players hold, to check their next clicks against.
fn remember(mut commands: Commands, mut clients: Query<Seen, (With<Client>, ChangedHands)>) {
    for (entity, inventory, cursor, held) in &mut clients {
        let now = Held {
            slots: slots_of(inventory),
            cursor: cursor.0.clone(),
        };
        match held {
            Some(mut held) => *held = now,
            None => {
                commands.entity(entity).insert(now);
            }
        }
    }
}

/// Checks the clicks of one round of packets, before anything acts on them.
#[allow(clippy::too_many_arguments)] // What a click can touch.
#[allow(clippy::type_complexity)]
fn guard(
    mut clicks: EventReader<ClickSlotEvent>,
    drops: Res<Events<DropItemStackEvent>>,
    mut seen: Local<ManualEventReader<DropItemStackEvent>>,
    mut vetoed: ResMut<Vetoed>,
    mut clients: Query<
        (
            &mut Inventory,
            &mut CursorItem,
            Option<&OpenInventory>,
            &Held,
        ),
        With<Client>,
    >,
    mut views: Query<(Entity, &mut View, &mut Inventory), Without<Client>>,
    mut chests: Query<&mut Chest>,
) {
    let dropped: Vec<_> = seen.read_with_id(&drops).collect();
    // Valence reports some drops, from a chest slot among them, only as drops.
    let mut clicked: Vec<_> = clicks.read().map(|event| event.client).collect();
    clicked.extend(dropped.iter().map(|(drop, _)| drop.client));
    let mut listed = HashSet::new();
    clicked.retain(|client| listed.insert(*client));
    for client in clicked {
        let Ok((mut inventory, mut cursor, open, held)) = clients.get_mut(client) else {
            continue;
        };
        let window = open.and_then(|open| views.get_mut(open.entity).ok());
        let own: Vec<_> = dropped
            .iter()
            .filter(|(drop, _)| drop.client == client)
            .collect();
        let mut outcome = None;
        let honest = match &window {
            Some((_, view, shown)) => {
                let Ok(chest) = chests.get(view.chest) else {
                    continue;
                };
                // Someone else's click came first in this round.
                let fresh = chest.slots == view.base;
                let before = held.slots.iter().chain([&held.cursor]).chain(&chest.slots);
                let after = inventory.slots().chain([&cursor.0]).chain(shown.slots());
                let after = after.chain(own.iter().map(|(drop, _)| &drop.stack));
                outcome = Some(view.chest);
                fresh && same_items(before, after)
            }
            None => {
                let before = held.slots.iter().chain([&held.cursor]);
                let after = inventory.slots().chain([&cursor.0]);
                let after = after.chain(own.iter().map(|(drop, _)| &drop.stack));
                same_items(before, after)
            }
        };
        // No client can put anything into the crafting result or, but for
        // armor, into an armor slot, and nothing would give it back from there.
        let misplaced = [0, 5, 6, 7, 8].into_iter().any(|slot| {
            let stack = inventory.slot(slot);
            !stack.is_empty() && !items::bound(stack)
        });
        if !honest || misplaced {
            vetoed.0.extend(own.iter().map(|(_, id)| *id));
            for (slot, stack) in (0..).zip(&held.slots) {
                inventory.set_slot(slot, stack.clone());
            }
            items::resend(&mut inventory, open.is_some());
            cursor.0.clone_from(&held.cursor);
            cursor.set_changed();
            if let Some((_, mut view, mut shown)) = window {
                if let Ok(chest) = chests.get(view.chest) {
                    show(&mut view, &mut shown, &chest.slots);
                }
            }
            continue;
        }
        let (Some(id), Some((entity, mut view, mut shown))) = (outcome, window) else {
            continue;
        };
        let Ok(mut chest) = chests.get_mut(id) else {
            continue;
        };
        // Gear does not stay in chests; `items` gives it back.
        for slot in 0..SIZE {
            if items::bound(shown.slot(slot)) {
                shown.set_slot(slot, ItemStack::EMPTY);
                shown.changed = u64::MAX;
            }
        }
        let now = slots_of(&shown);
        if now == chest.slots {
            continue;
        }
        chest.slots = now;
        view.base.clone_from(&chest.slots);
        for (other, mut view, mut shown) in &mut views {
            if other != entity && view.chest == id {
                show(&mut view, &mut shown, &chest.slots);
            }
        }
    }
}

/// Writes a chest into a window and sends all of it, so that any click that the
/// viewer made before seeing this is refused.
fn show(view: &mut View, window: &mut Inventory, slots: &[ItemStack]) {
    for (index, stack) in (0..).zip(slots) {
        window.set_slot(index, stack.clone());
    }
    window.changed = u64::MAX;
    view.base = slots.to_vec();
}

/// Closes windows that should not be open, and tidies up after closed ones.
#[allow(clippy::too_many_arguments)] // What a chest touches.
fn tidy(
    mut commands: Commands,
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    mut players: Query<Holder, Without<View>>,
    mut views: Query<(Entity, &mut View, &mut Inventory, &MatchScoped), Without<Despawned>>,
    chests: Query<(Entity, &Chest, &MatchScoped), Without<Despawned>>,
    mut clients: Query<(&mut Client, &Player)>,
    mut signals: EventWriter<ChestClosed>,
) {
    for (entity, chest, scope) in &chests {
        // An ender chest goes with its owner: out of the game, or out of the match.
        if let Owner::Player(owner) = chest.owner {
            // It waits for one who may still come back.
            let away = matches
                .get(scope.0)
                .is_ok_and(|game| game.away.iter().any(|away| away.old == owner));
            let gone = players.get(owner).map_or(!away, |(player, ..)| {
                !away && (player.match_id != Some(scope.0) || player.life == Life::Eliminated)
            });
            if gone {
                commands.entity(entity).insert(Despawned);
            }
        }
    }
    let mut closed = Vec::new();
    let mut staying = Vec::new();
    for (entity, mut view, mut window, scope) in &mut views {
        let chest = chests.get(view.chest);
        // A chest made this tick is not there yet.
        let Ok((player, position, open, mut inventory, mut cursor)) = players.get_mut(view.player)
        else {
            commands.entity(entity).insert(Despawned);
            closed.push((scope.0, view.pos, view.ender));
            continue;
        };
        let looking = open.is_some_and(|open| open.entity == entity);
        let allowed = player.alive().is_some_and(|seat| {
            matches.get(seat.id).is_ok_and(|game| {
                game.playing()
                    && at(game, view.pos, view.player, seat.team).is_some_and(|c| c.is_ok())
            })
        }) && in_reach(&gameplay, physics::eye(position.0, false), view.pos, 2.0);
        if looking && allowed {
            if let Ok((_, chest, _)) = chest {
                if chest.slots != view.base {
                    show(&mut view, &mut window, &chest.slots);
                }
            }
            staying.push((scope.0, view.pos));
            continue;
        }
        if looking {
            commands.entity(view.player).remove::<OpenInventory>();
        }
        // The server closed it, so no close packet will return the cursor item.
        if open.is_none_or(|open| open.entity == entity) && !cursor.0.is_empty() {
            let left = items::store_stack(&mut inventory, &cursor.0);
            let stack = cursor.0.clone().with_count(left);
            cursor.0 = if left > 0 { stack } else { ItemStack::EMPTY };
            items::resend(&mut inventory, false);
        }
        commands.entity(entity).insert(Despawned);
        closed.push((scope.0, view.pos, view.ender));
    }
    for (id, pos, ender) in closed {
        let viewers = staying.iter().filter(|&&other| other == (id, pos)).count();
        lid(&mut clients, id, pos, ender, viewers);
        signals.send(ChestClosed { id, pos, ender });
    }
}

/// Tells everyone about a lid that has just been opened.
fn opened(
    mut events: EventReader<ChestOpened>,
    views: Query<(&View, &MatchScoped), Without<Despawned>>,
    mut clients: Query<(&mut Client, &Player)>,
) {
    for event in events.read() {
        let viewers = views
            .iter()
            .filter(|(view, scope)| scope.0 == event.id && view.pos == event.pos)
            .count();
        lid(
            &mut clients,
            event.id,
            event.pos,
            event.ender,
            viewers.max(1),
        );
    }
}

fn forget(mut vetoed: ResMut<Vetoed>) {
    vetoed.0.clear();
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Vetoed>()
        .add_systems(EventLoopUpdate, use_chests)
        .add_systems(EventLoopPostUpdate, (guard, remember).chain())
        .add_systems(Update, build.in_set(GameSet::Present))
        .add_systems(
            Update,
            ((hand_back, tidy).chain(), opened).in_set(GameSet::Present),
        )
        // Everything since the last tick, before the first packet of this one.
        .add_systems(First, remember)
        .add_systems(Last, forget);
}

#[cfg(test)]
mod tests;
