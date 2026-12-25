//! Works out what a click in a window does. Clients before and after 1.20.1
//! describe a click by its kind only, or in a format of their own, so the
//! server predicts the result from the stacks it last sent. The rules are those
//! of the vanilla client, which has already shown the player its own result.

use std::borrow::Cow;

use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::{ClickMode, SlotChange};
use valence::protocol::packets::play::ClickSlotC2s;
use valence::protocol::VarInt;

/// The shop slots replace the crafting and armor slots of the player's own
/// window, so all other slots have the same number in both.
pub const SHOP_SLOTS: usize = 9;
const HOTBAR: usize = 36;
const OFFHAND: usize = 45;
const OUTSIDE: i16 = -999;

/// A window as the client sees it.
pub struct Window<'a> {
    pub id: u8,
    pub state: VarInt,
    /// 45 slots, or 46 in the player's own window from 1.9.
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
        let shop = window.id != 0;
        if shop && slot < SHOP_SLOTS {
            return match (mode, button) {
                // The game sells the item. Valence then sends both windows again.
                (0 | 1, 0 | 1) => {
                    window.packet(ClickMode::Click, index, button, vec![], cursor.clone())
                }
                _ => Outcome::Refused,
            };
        }
        if !shop && slot == 0 {
            return Outcome::Refused; // There are no crafting recipes.
        }
        let stack = window.slots[slot];
        let mut slots = Slots::new(window);
        match (mode, button) {
            // Nothing in the game fits an armor slot, so they stay empty.
            (0..=4, _) if !shop && (5..9).contains(&slot) => Outcome::Nothing,
            (0, 0 | 1) => {
                let (stack, cursor) = predict(stack, cursor, button);
                let changes = vec![SlotChange { idx: index, stack }];
                window.packet(ClickMode::Click, index, button, changes, cursor)
            }
            (1, 0 | 1) if shop => {
                // The client puts the stack in a free shop slot, if there is one.
                if window.slots[..SHOP_SLOTS]
                    .iter()
                    .any(|slot| slot.is_empty())
                {
                    return Outcome::Refused;
                }
                Outcome::Nothing
            }
            (1, 0 | 1) => {
                let mut left = stack.clone();
                if left.item == ItemKind::Shield
                    && slot != OFFHAND
                    && window
                        .slots
                        .get(OFFHAND)
                        .is_some_and(|slot| slot.is_empty())
                {
                    slots.fill(&mut left, OFFHAND..OFFHAND + 1);
                } else {
                    slots.fill(
                        &mut left,
                        match slot {
                            9..HOTBAR => HOTBAR..OFFHAND,
                            HOTBAR..OFFHAND => 9..HOTBAR,
                            _ => 9..OFFHAND,
                        },
                    );
                }
                slots.set(slot, left);
                slots.packet(window, index, cursor.clone())
            }
            (2, 0..=8 | 40) => {
                let other = if button == 40 {
                    OFFHAND
                } else {
                    HOTBAR + button as usize
                };
                let Some(&target) = window.slots.get(other) else {
                    return Outcome::Refused;
                };
                // Older clients do not swap with the crafting slots.
                let grid = slot < SHOP_SLOTS && !stack.is_empty() && !target.is_empty();
                if !cursor.is_empty() || grid {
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
                let first = usize::from(!shop);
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
            let stack = window.slots[slot];
            let locked = window.id == 0 && matches!(slot, 0 | 5..=8);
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
        if window.id != 0 && dragged.iter().any(|&slot| slot < SHOP_SLOTS) {
            return Outcome::Refused;
        }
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
    fn fill(&mut self, stack: &mut ItemStack, range: std::ops::Range<usize>) {
        for slot in &mut self.after[range.clone()] {
            if !stack.is_empty() && same(slot, stack) {
                let amount = stack.count.min(slot.item.max_stack() - slot.count).max(0);
                slot.count += amount;
                *stack = count(stack, stack.count - amount);
            }
        }
        if let Some(slot) = self.after[range].iter_mut().find(|slot| slot.is_empty()) {
            *slot = std::mem::replace(stack, ItemStack::EMPTY);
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
            }
        }

        fn click(&mut self, index: i16, button: i8, mode: i32) -> Outcome {
            let window = Window {
                id: self.id,
                state: VarInt(0),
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
    fn shop_items_are_bought_but_never_moved() {
        let mut player = Player::new(&[(0, IRON, 1), (36, WOOL, 3)]);
        player.id = 1;
        for mode in [0, 1] {
            let Outcome::Packet(packet) = player.click(0, 0, mode) else {
                panic!("a purchase");
            };
            assert_eq!(packet.mode, ClickMode::Click);
            assert!(packet.slot_changes.is_empty() && packet.carried_item.is_empty());
        }
        for (index, button, mode) in [(0, 2, 2), (0, 0, 4), (36, 0, 1)] {
            assert!(matches!(
                player.click(index, button, mode),
                Outcome::Refused
            ));
        }
        player.expect(0, &[(0, IRON, 1), (36, WOOL, 3)]);
    }
}
