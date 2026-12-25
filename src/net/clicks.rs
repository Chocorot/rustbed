//! Works out what a click in a window does. Clients before and after 1.20.1
//! describe a click by its kind only, or in a format of their own, so the
//! server predicts the result from the stacks it last sent. The rules are those
//! of the vanilla client, which has already shown the player its own result.
//!
//! # What the game must do
//!
//! Every window of 1 to 6 rows of nine is one of two things:
//!
//! - A **menu** (shop, map picker) unless its title says otherwise. The game
//!   must set `Inventory::readonly`. Nothing in it ever moves. A click arrives
//!   as a `ClickSlotC2s` with the clicked slot, no slot changes, and the mode
//!   the player used: `Click`, `ShiftClick`, `Hotbar` with the number key (0 to
//!   8) or 40 for the offhand key as the button, `DropKey`, or
//!   `CreativeMiddleClick`. Valence turns all of them into `ClickSlotEvent`s
//!   except `DropKey`, which the game reads from `PacketEvent`s.
//! - A **chest** (team chest, ender chest) if its title was made with
//!   [`chest_title`]. The game must leave `readonly` off. All vanilla moves
//!   work and arrive as `ClickSlotEvent`s with their slot changes. No items are
//!   made or lost.
//!
//! The player's own window (ID 0) moves like a chest. Armor can be put on, so
//! a game that keeps armor on players has to guard slots 5 to 8 itself, for
//! instance by writing them back.

use std::borrow::Cow;
use std::ops::Range;

use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::{ClickMode, SlotChange};
use valence::protocol::packets::play::ClickSlotC2s;
use valence::protocol::VarInt;

/// Marks the title of a window whose items may be moved. Clients keep it as the
/// text to insert on a click, which a window title never offers.
const CHEST: &str = "rustbed:chest";

/// The title of a window that is a real chest instead of a menu.
#[allow(dead_code)] // The game opens its chests with it.
pub fn chest_title(title: impl Into<Text>) -> Text {
    let mut title = title.into();
    title.insertion = Some(CHEST.into());
    title
}

pub fn is_chest(title: &Text) -> bool {
    title.insertion.as_deref() == Some(CHEST)
}

/// Where the main inventory and hotbar start in the player's own window.
pub const MAIN: usize = 9;
const HOTBAR: usize = 36;
pub const OFFHAND: usize = 45;
const ARMOR: Range<usize> = 5..9;
const OUTSIDE: i16 = -999;

/// A window as the client sees it.
pub struct Window<'a> {
    pub id: u8,
    pub state: VarInt,
    /// The number of slots above the player's inventory, 0 in their own window.
    pub size: usize,
    pub chest: bool,
    /// The container and the 36 slots of the inventory, or 45 to 46 slots in
    /// the player's own window.
    pub slots: Vec<&'a ItemStack>,
    pub cursor: &'a ItemStack,
}

pub enum Outcome {
    /// The client must get the window again.
    Refused,
    /// The click changes nothing yet.
    Nothing,
    Packet(ClickSlotC2s<'static>),
}

#[derive(Default)]
pub struct Clicks {
    /// The mouse button and the slots of the drag in progress.
    drag: Option<(i8, Vec<usize>)>,
}

impl Clicks {
    pub fn apply(&mut self, window: &Window, index: i16, button: i8, mode: i32) -> Outcome {
        if mode == 5 {
            return self.drag(window, index, button);
        }
        self.drag = None;
        let cursor = window.cursor;
        if index == OUTSIDE {
            return match (mode, button) {
                (0, _) if cursor.is_empty() => Outcome::Nothing,
                (0, 0) => window.packet(ClickMode::Click, index, 0, vec![], ItemStack::EMPTY),
                // The game puts back what Valence drops too much.
                (0, 1) => window.packet(
                    ClickMode::Click,
                    index,
                    1,
                    vec![],
                    count(cursor, cursor.count - 1),
                ),
                _ => Outcome::Nothing,
            };
        }
        let Some(slot) = usize::try_from(index)
            .ok()
            .filter(|&slot| slot < window.slots.len())
        else {
            return Outcome::Refused;
        };
        if window.menu(slot) {
            return window.choose(index, button, mode);
        }
        let own = window.id == 0;
        if own && slot == 0 {
            return Outcome::Refused; // There are no crafting recipes.
        }
        let stack = window.slots[slot];
        let mut slots = Slots::new(window);
        match (mode, button) {
            (0, 0 | 1) if own && ARMOR.contains(&slot) && !cursor.is_empty() => {
                if armor_slot(cursor.item) != Some(slot) {
                    return Outcome::Nothing;
                }
                // Only one piece fits, whatever the stack allows.
                if !stack.is_empty() && cursor.count > 1 {
                    return Outcome::Nothing;
                }
                slots.set(slot, count(cursor, 1));
                let left = if stack.is_empty() {
                    count(cursor, cursor.count - 1)
                } else {
                    stack.clone()
                };
                slots.packet(window, index, left)
            }
            (0, 0 | 1) => {
                let (stack, cursor) = predict(stack, cursor, button);
                let changes = vec![SlotChange { idx: index, stack }];
                window.packet(ClickMode::Click, index, button, changes, cursor)
            }
            // The client would move the stack into a menu, which refuses it.
            (1, 0 | 1) if !own && !window.chest => Outcome::Refused,
            (1, 0 | 1) => {
                let mut left = stack.clone();
                window.shift(&mut slots, slot, &mut left);
                slots.set(slot, left);
                slots.packet(window, index, cursor.clone())
            }
            (2, 0..=8 | 40) => {
                // Containers have no offhand slot to swap with.
                if !own && button == 40 {
                    return Outcome::Refused;
                }
                let other = match button {
                    40 => OFFHAND,
                    key if own => HOTBAR + key as usize,
                    key => window.size + HOTBAR - MAIN + key as usize,
                };
                let Some(&target) = window.slots.get(other) else {
                    return Outcome::Refused;
                };
                // Older clients do not swap with the crafting slots.
                let grid = own && slot < MAIN && !stack.is_empty() && !target.is_empty();
                let unfit = own
                    && ARMOR.contains(&slot)
                    && !target.is_empty()
                    && (armor_slot(target.item) != Some(slot) || target.count > 1);
                if !cursor.is_empty() || grid || unfit {
                    return Outcome::Refused;
                }
                slots.set(slot, target.clone());
                slots.set(other, stack.clone());
                slots.packet(window, index, ItemStack::EMPTY)
            }
            (4, 0 | 1) if cursor.is_empty() && !stack.is_empty() => {
                let left = if button == 0 { stack.count - 1 } else { 0 };
                let changes = vec![SlotChange {
                    idx: index,
                    stack: count(stack, left),
                }];
                window.packet(ClickMode::DropKey, index, button, changes, ItemStack::EMPTY)
            }
            (4, _) => Outcome::Nothing,
            (6, 0) if cursor.is_empty() || !stack.is_empty() => Outcome::Nothing,
            (6, 0) => {
                let mut cursor = cursor.clone();
                let first = match () {
                    _ if own => 1,
                    _ if window.chest => 0,
                    _ => window.size,
                };
                // Full stacks are the last ones to be taken from.
                for full in [false, true] {
                    for from in first..window.slots.len() {
                        let stack = slots.get(from).clone();
                        let room = cursor.item.max_stack() - cursor.count;
                        if room <= 0
                            || !same(&stack, &cursor)
                            || full != (stack.count >= stack.item.max_stack())
                        {
                            continue;
                        }
                        let amount = room.min(stack.count);
                        cursor.count += amount;
                        slots.set(from, count(&stack, stack.count - amount));
                    }
                }
                slots.packet(window, index, cursor)
            }
            _ => Outcome::Refused,
        }
    }

    /// A drag arrives as a start, one click for each slot, and an end.
    fn drag(&mut self, window: &Window, index: i16, button: i8) -> Outcome {
        let cursor = window.cursor;
        let (kind, step) = (button >> 2, button & 3);
        if !matches!(kind, 0 | 1) || cursor.is_empty() {
            self.drag = None;
            return Outcome::Refused;
        }
        if step == 0 {
            self.drag = Some((kind, Vec::new()));
            return Outcome::Nothing;
        }
        let Some((_, dragged)) = self.drag.as_mut().filter(|(started, _)| *started == kind) else {
            return Outcome::Refused;
        };
        if step == 1 {
            let slot = usize::try_from(index).unwrap_or(usize::MAX);
            if slot >= window.slots.len() {
                return Outcome::Refused;
            }
            if window.menu(slot) {
                self.drag = None;
                return Outcome::Refused;
            }
            let stack = window.slots[slot];
            let locked = window.id == 0 && (slot == 0 || ARMOR.contains(&slot));
            if !locked
                && !dragged.contains(&slot)
                && (stack.is_empty() || same(stack, cursor))
                && usize::from(cursor.count.unsigned_abs()) > dragged.len()
            {
                dragged.push(slot);
            }
            return Outcome::Nothing;
        }
        let dragged = std::mem::take(dragged);
        self.drag = None;
        if dragged.is_empty() {
            return Outcome::Nothing;
        }
        let share = if kind == 0 {
            cursor.count / dragged.len() as i8
        } else {
            1
        };
        let mut slots = Slots::new(window);
        let mut left = cursor.count;
        for slot in dragged {
            let held = slots.get(slot).count.max(0);
            let amount = share.min(cursor.item.max_stack() - held).min(left).max(0);
            left -= amount;
            slots.set(slot, count(cursor, held + amount));
        }
        slots.packet(window, index, count(cursor, left))
    }
}

impl Window<'_> {
    /// Whether a slot holds something that can only be chosen.
    fn menu(&self, slot: usize) -> bool {
        !self.chest && slot < self.size
    }

    /// A click on a menu slot, which the game reads as a choice.
    fn choose(&self, index: i16, button: i8, mode: i32) -> Outcome {
        let cursor = self.cursor.clone();
        let free = cursor.is_empty();
        let (mode, carried) = match (mode, button) {
            (1, 0 | 1) if free => (ClickMode::ShiftClick, ItemStack::EMPTY),
            (0 | 1, 0 | 1) => (ClickMode::Click, cursor),
            (2, 0..=8 | 40) if free => (ClickMode::Hotbar, ItemStack::EMPTY),
            (3, 2) => (ClickMode::CreativeMiddleClick, cursor),
            (4, 0 | 1) if free => (ClickMode::DropKey, ItemStack::EMPTY),
            _ => return Outcome::Refused,
        };
        self.packet(mode, index, button, vec![], carried)
    }

    /// Where a shift-click takes a stack.
    fn shift(&self, slots: &mut Slots, slot: usize, stack: &mut ItemStack) {
        if self.id != 0 {
            let inventory = self.size..self.size + OFFHAND - MAIN;
            return if slot < self.size {
                // Out of a chest, the hotbar fills first, from the right.
                slots.fill(stack, inventory.rev())
            } else {
                slots.fill(stack, 0..self.size)
            };
        }
        let empty = |slot: usize| self.slots.get(slot).is_some_and(|slot| slot.is_empty());
        if let Some(armor) = armor_slot(stack.item).filter(|&armor| armor != slot) {
            if !stack.is_empty() && !ARMOR.contains(&slot) && empty(armor) {
                slots.set(armor, count(stack, 1));
                *stack = count(stack, stack.count - 1);
                return;
            }
        }
        if stack.item == ItemKind::Shield && slot != OFFHAND && empty(OFFHAND) {
            return slots.fill(stack, OFFHAND..OFFHAND + 1);
        }
        match slot {
            MAIN..HOTBAR => slots.fill(stack, HOTBAR..OFFHAND),
            HOTBAR..OFFHAND => slots.fill(stack, MAIN..HOTBAR),
            _ => slots.fill(stack, MAIN..OFFHAND),
        }
    }

    fn packet(
        &self,
        mode: ClickMode,
        slot_idx: i16,
        button: i8,
        slot_changes: Vec<SlotChange>,
        carried_item: ItemStack,
    ) -> Outcome {
        Outcome::Packet(ClickSlotC2s {
            window_id: self.id,
            state_id: self.state,
            slot_idx,
            button,
            mode,
            slot_changes: Cow::Owned(slot_changes),
            carried_item,
        })
    }
}

/// The slots of a window with the changes of one click.
struct Slots {
    before: Vec<ItemStack>,
    after: Vec<ItemStack>,
}

impl Slots {
    fn new(window: &Window) -> Self {
        let before: Vec<_> = window.slots.iter().map(|&slot| slot.clone()).collect();
        Self {
            after: before.clone(),
            before,
        }
    }

    fn get(&self, slot: usize) -> &ItemStack {
        &self.after[slot]
    }

    fn set(&mut self, slot: usize, stack: ItemStack) {
        self.after[slot] = stack;
    }

    /// Adds to the stacks of the same item, then uses the first free slot.
    fn fill(&mut self, stack: &mut ItemStack, range: impl Iterator<Item = usize> + Clone) {
        for index in range.clone() {
            let slot = &mut self.after[index];
            if !stack.is_empty() && same(slot, stack) {
                let amount = stack.count.min(slot.item.max_stack() - slot.count).max(0);
                slot.count += amount;
                *stack = count(stack, stack.count - amount);
            }
        }
        let mut range = range;
        if let Some(index) = range.find(|&index| self.after[index].is_empty()) {
            self.after[index] = std::mem::replace(stack, ItemStack::EMPTY);
        }
    }

    /// Valence accepts any rearrangement as a double click, as long as no item
    /// is created or lost. It checks other kinds too narrowly for some moves.
    fn packet(self, window: &Window, index: i16, cursor: ItemStack) -> Outcome {
        let changes: Vec<_> = (0i16..)
            .zip(self.before.into_iter().zip(self.after))
            .filter(|(_, (before, after))| before != after)
            .map(|(idx, (_, stack))| SlotChange { idx, stack })
            .collect();
        if changes.is_empty() {
            return Outcome::Nothing;
        }
        window.packet(ClickMode::DoubleClick, index, 0, changes, cursor)
    }
}

fn predict(stack: &ItemStack, cursor: &ItemStack, button: i8) -> (ItemStack, ItemStack) {
    if cursor.is_empty() {
        let amount = if button == 0 {
            stack.count
        } else {
            (stack.count + 1) / 2
        };
        (count(stack, stack.count - amount), count(stack, amount))
    } else if stack.is_empty() || same(stack, cursor) {
        let limit = cursor.item.max_stack() - stack.count.max(0);
        let amount = if button == 0 { cursor.count } else { 1 }.min(limit.max(0));
        (
            count(cursor, stack.count.max(0) + amount),
            count(cursor, cursor.count - amount),
        )
    } else {
        (cursor.clone(), stack.clone())
    }
}

/// The slot of the player's own window that an item is worn in.
fn armor_slot(item: ItemKind) -> Option<usize> {
    let name = item.to_str();
    Some(match name {
        "elytra" => 6,
        "carved_pumpkin" => 5,
        _ if name.ends_with("_helmet") || name.ends_with("_head") || name.ends_with("_skull") => 5,
        _ if name.ends_with("_chestplate") => 6,
        _ if name.ends_with("_leggings") => 7,
        _ if name.ends_with("_boots") => 8,
        _ => return None,
    })
}

fn same(a: &ItemStack, b: &ItemStack) -> bool {
    !a.is_empty() && a.item == b.item && a.nbt == b.nbt
}

fn count(stack: &ItemStack, amount: i8) -> ItemStack {
    if amount <= 0 {
        ItemStack::EMPTY
    } else {
        stack.clone().with_count(amount)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WOOL: ItemKind = ItemKind::RedWool;
    const IRON: ItemKind = ItemKind::IronIngot;

    struct Player {
        clicks: Clicks,
        slots: Vec<ItemStack>,
        cursor: ItemStack,
        id: u8,
        size: usize,
        chest: bool,
    }

    impl Player {
        fn new(items: &[(usize, ItemKind, i8)]) -> Self {
            let mut slots = vec![ItemStack::EMPTY; 46];
            for &(slot, kind, count) in items {
                slots[slot] = ItemStack::new(kind, count, None);
            }
            Self {
                clicks: Clicks::default(),
                slots,
                cursor: ItemStack::EMPTY,
                id: 0,
                size: 0,
                chest: false,
            }
        }

        /// A window with one row above the inventory.
        fn container(chest: bool, items: &[(usize, ItemKind, i8)]) -> Self {
            let mut player = Self::new(items);
            player.slots.truncate(9 + 36);
            (player.id, player.size, player.chest) = (1, 9, chest);
            player
        }

        fn click(&mut self, index: i16, button: i8, mode: i32) -> Outcome {
            let window = Window {
                id: self.id,
                state: VarInt(0),
                size: self.size,
                chest: self.chest,
                slots: self.slots.iter().collect(),
                cursor: &self.cursor,
            };
            let outcome = self.clicks.apply(&window, index, button, mode);
            if let Outcome::Packet(packet) = &outcome {
                for change in packet.slot_changes.iter() {
                    self.slots[change.idx as usize] = change.stack.clone();
                }
                self.cursor = packet.carried_item.clone();
            }
            outcome
        }

        #[track_caller]
        fn expect(&self, cursor: i8, items: &[(usize, ItemKind, i8)]) {
            let held: Vec<_> = (0..)
                .zip(&self.slots)
                .filter(|(_, stack)| !stack.is_empty())
                .map(|(slot, stack)| (slot, stack.item, stack.count))
                .collect();
            assert_eq!(held, items);
            assert_eq!(self.cursor.count.max(0), cursor);
        }
    }

    #[test]
    fn shift_click_fills_stacks_before_free_slots() {
        let mut player = Player::new(&[(9, WOOL, 40), (37, WOOL, 50), (38, IRON, 1)]);
        player.click(9, 0, 1);
        player.expect(0, &[(36, WOOL, 26), (37, WOOL, 64), (38, IRON, 1)]);
        player.click(38, 0, 1);
        player.expect(0, &[(9, IRON, 1), (36, WOOL, 26), (37, WOOL, 64)]);
        // Nowhere to go: a full hotbar.
        let full: Vec<_> = (36..45).map(|slot| (slot, IRON, 64)).collect();
        let mut player = Player::new(&[&[(9, WOOL, 1)], full.as_slice()].concat());
        assert!(matches!(player.click(9, 0, 1), Outcome::Nothing));
    }

    #[test]
    fn shift_click_puts_the_shield_in_the_offhand() {
        let mut player = Player::new(&[(36, ItemKind::Shield, 1)]);
        player.click(36, 0, 1);
        player.expect(0, &[(45, ItemKind::Shield, 1)]);
    }

    #[test]
    fn number_keys_swap_with_the_hotbar() {
        let mut player = Player::new(&[(9, WOOL, 40), (37, IRON, 5)]);
        player.click(9, 1, 2);
        player.expect(0, &[(9, IRON, 5), (37, WOOL, 40)]);
        player.click(9, 40, 2);
        player.expect(0, &[(37, WOOL, 40), (45, IRON, 5)]);
    }

    #[test]
    fn the_drop_key_drops_one_or_all() {
        let mut player = Player::new(&[(9, WOOL, 40)]);
        let Outcome::Packet(packet) = player.click(9, 0, 4) else {
            panic!("dropped");
        };
        assert_eq!(packet.mode, ClickMode::DropKey);
        player.expect(0, &[(9, WOOL, 39)]);
        player.click(9, 1, 4);
        player.expect(0, &[]);
    }

    #[test]
    fn dragging_spreads_the_carried_stack() {
        let mut player = Player::new(&[(10, WOOL, 60)]);
        player.cursor = ItemStack::new(WOOL, 32, None);
        for (index, button) in [(-999, 0), (9, 1), (10, 1), (11, 1), (-999, 2)] {
            player.click(index, button, 5);
        }
        // Ten each, but only four fit on the second one.
        player.expect(8, &[(9, WOOL, 10), (10, WOOL, 64), (11, WOOL, 10)]);
        for (index, button) in [(-999, 4), (12, 5), (13, 5), (-999, 6)] {
            player.click(index, button, 5);
        }
        let ones = [(12, WOOL, 1), (13, WOOL, 1)];
        let first = [(9, WOOL, 10), (10, WOOL, 64), (11, WOOL, 10)];
        player.expect(6, &[first.as_slice(), &ones].concat());
    }

    #[test]
    fn double_click_collects_small_stacks_first() {
        let mut player = Player::new(&[(9, WOOL, 64), (20, WOOL, 10), (40, WOOL, 5)]);
        player.cursor = ItemStack::new(WOOL, 1, None);
        player.click(30, 0, 6);
        player.expect(64, &[(9, WOOL, 16)]);
    }

    #[test]
    fn menu_slots_are_chosen_but_never_moved() {
        let mut player = Player::container(false, &[(0, IRON, 1), (36, WOOL, 3)]);
        for (button, mode, expected) in [
            (0, 0, ClickMode::Click),
            (1, 0, ClickMode::Click),
            (0, 1, ClickMode::ShiftClick),
            (2, 2, ClickMode::Hotbar),
            (40, 2, ClickMode::Hotbar),
            (0, 4, ClickMode::DropKey),
            (2, 3, ClickMode::CreativeMiddleClick),
        ] {
            let Outcome::Packet(packet) = player.click(0, button, mode) else {
                panic!("{expected:?}");
            };
            assert_eq!(
                (packet.mode, packet.button, packet.slot_idx),
                (expected, button, 0)
            );
            assert!(packet.slot_changes.is_empty() && packet.carried_item.is_empty());
        }
        for (index, button, mode) in [(36, 0, 1), (0, 0, 6)] {
            assert!(matches!(
                player.click(index, button, mode),
                Outcome::Refused
            ));
        }
        player.expect(0, &[(0, IRON, 1), (36, WOOL, 3)]);
    }

    #[test]
    fn a_chest_takes_every_kind_of_move() {
        // The last hotbar slot of a one-row window is 44.
        let mut player = Player::container(true, &[(0, IRON, 5), (9, WOOL, 3)]);
        player.click(0, 0, 1);
        player.expect(0, &[(9, WOOL, 3), (44, IRON, 5)]);
        player.click(9, 0, 1);
        player.expect(0, &[(0, WOOL, 3), (44, IRON, 5)]);
        player.click(0, 8, 2);
        player.expect(0, &[(0, IRON, 5), (44, WOOL, 3)]);
        player.click(0, 0, 0);
        player.click(1, 1, 0);
        player.expect(4, &[(1, IRON, 1), (44, WOOL, 3)]);
    }

    #[test]
    fn armor_goes_only_where_it_is_worn() {
        let boots = ItemKind::IronBoots;
        let mut player = Player::new(&[(36, boots, 1), (37, WOOL, 1)]);
        player.click(36, 0, 1);
        player.expect(0, &[(8, boots, 1), (37, WOOL, 1)]);
        assert!(matches!(player.click(5, 1, 2), Outcome::Refused));
        player.click(8, 0, 1);
        player.expect(0, &[(9, boots, 1), (37, WOOL, 1)]);
    }
}
