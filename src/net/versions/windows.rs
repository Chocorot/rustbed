//! The windows a client has, as the server last sent them. Every release uses
//! this, 1.20.1 included, so that menus and chests behave the same everywhere;
//! `clicks` holds the contract.

use std::borrow::Cow;

use anyhow::Result;
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::ClickMode;
use valence::protocol::packets::play::{
    ClickSlotC2s, InventoryS2c, OpenScreenS2c, ScreenHandlerSlotUpdateS2c,
};
use valence::protocol::{Decode, Encode, PacketEncoder, VarInt};

use super::super::clicks::{is_chest, Clicks, Outcome, Window, MAIN, OFFHAND};
use super::entities;
use super::items::{digging, stack};
use super::table::*;
use super::tables::Out;

const PLAYER_SLOTS: usize = 46;
const HOTBAR: usize = 36;

pub(in crate::net) struct Windows {
    /// None for 1.20.1, whose packets reach the client as the game wrote them.
    table: Option<&'static Table>,
    /// The open container, 0 when there is none.
    id: u8,
    size: usize,
    chest: bool,
    revision: VarInt,
    player: Vec<ItemStack>,
    container: Vec<ItemStack>,
    cursor: ItemStack,
    clicks: Clicks,
    /// The container that the client closed last, and its size.
    closed: Option<(u8, usize)>,
    /// The selected place in the hotbar.
    held: usize,
    /// The bonus for digging that the client was last told of.
    digging: f64,
}

impl Windows {
    pub fn new(table: Option<&'static Table>) -> Self {
        Self {
            table,
            id: 0,
            size: 0,
            chest: false,
            revision: VarInt(0),
            player: vec![ItemStack::EMPTY; PLAYER_SLOTS],
            container: Vec::new(),
            cursor: ItemStack::EMPTY,
            clicks: Clicks::default(),
            closed: None,
            held: 0,
            digging: 0.0,
        }
    }

    pub fn select(&mut self, slot: u16) {
        if slot < 9 {
            self.held = slot.into();
        }
    }

    /// Tells the client when the item in its hand digs at another speed. Call
    /// this after everything that may change the item.
    pub fn dig(&mut self, encoder: &mut PacketEncoder) -> Result<()> {
        let bonus = digging(&self.player[HOTBAR + self.held]);
        let Some(table) = self.table.filter(|_| bonus != self.digging) else {
            return Ok(());
        };
        self.digging = bonus;
        entities::mining(table, bonus, encoder)
    }

    pub fn open(&mut self, p: OpenScreenS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
        // Rustbed only opens rows of nine, one to six of them.
        let rows = p.window_type as usize + 1;
        if rows > 6 {
            return Ok(());
        }
        let id = u8::try_from(p.window_id.0)?;
        self.id = id;
        self.size = rows * 9;
        self.chest = is_chest(&p.window_title);
        self.container = vec![ItemStack::EMPTY; self.size];
        let Some(table) = self.table else {
            return Ok(());
        };
        table.write(encoder, Out::OpenWindow, |out| {
            if table.protocol < V1_14 {
                id.encode(&mut *out)?;
                let kind = if table.protocol == V1_8 {
                    "minecraft:chest"
                } else {
                    "minecraft:container"
                };
                kind.encode(&mut *out)?;
                table.text(&p.window_title, out)?;
                return (self.size as u8).encode(out);
            }
            VarInt(id.into()).encode(&mut *out)?;
            VarInt(rows as i32 - 1).encode(&mut *out)?;
            table.text(&p.window_title, out)
        })
    }

    pub fn close(&mut self, id: u8) {
        if id == self.id {
            self.id = 0;
            self.size = 0;
            self.chest = false;
            self.container.clear();
        }
    }

    /// The client closed a container. What the server sent for its slots since
    /// then went unseen, so the player's own window comes anew.
    pub fn left(&mut self, id: u8, encoder: &mut PacketEncoder) -> Result<()> {
        if id == 0 || id != self.id {
            return Ok(());
        }
        self.closed = Some((id, self.size));
        self.close(id);
        self.send(0, encoder)
    }

    pub fn contents(&mut self, p: InventoryS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
        self.revision = p.state_id;
        self.cursor = p.carried_item.into_owned();
        if p.window_id == 0 {
            for (slot, item) in self.player.iter_mut().zip(p.slots.iter()) {
                slot.clone_from(item);
            }
        } else if p.window_id == self.id {
            for (slot, item) in self.container.iter_mut().zip(p.slots.iter()) {
                slot.clone_from(item);
            }
        } else {
            return Ok(());
        }
        match self.table {
            Some(_) => self.send(p.window_id, encoder),
            None => Ok(()),
        }
    }

    /// The slots of a window as its client numbers them.
    fn slots(&self, id: u8) -> Vec<&ItemStack> {
        if id != 0 {
            let inventory = &self.player[MAIN..OFFHAND];
            return self.container.iter().chain(inventory).collect();
        }
        // 1.8 has no offhand.
        let offhand = self.table.is_none_or(|table| table.protocol > V1_8);
        self.player[..OFFHAND + usize::from(offhand)]
            .iter()
            .collect()
    }

    fn send(&self, id: u8, encoder: &mut PacketEncoder) -> Result<()> {
        let items = self.slots(id);
        let Some(table) = self.table else {
            return encoder.append_packet(&InventoryS2c {
                window_id: id,
                state_id: self.revision,
                slots: Cow::Owned(items.into_iter().cloned().collect()),
                carried_item: Cow::Borrowed(&self.cursor),
            });
        };
        table.write(encoder, Out::WindowItems, |out| {
            window(table, id, out)?;
            if table.protocol < V1_17_1 {
                (items.len() as i16).encode(&mut *out)?;
            } else {
                self.revision.encode(&mut *out)?;
                VarInt(items.len() as i32).encode(&mut *out)?;
            }
            for item in items {
                stack(table, item, out)?;
            }
            if table.protocol >= V1_17_1 {
                stack(table, &self.cursor, out)?;
            }
            Ok(())
        })?;
        if table.protocol < V1_17_1 {
            self.send_cursor(table, encoder)?;
        }
        Ok(())
    }

    fn send_cursor(&self, table: &Table, encoder: &mut PacketEncoder) -> Result<()> {
        if table.protocol < V1_21_2 {
            return self.send_slot(table, -1, -1, &self.cursor, encoder);
        }
        table.write(encoder, Out::SetCursor, |out| {
            stack(table, &self.cursor, out)
        })
    }

    fn send_slot(
        &self,
        table: &Table,
        id: i8,
        index: i16,
        item: &ItemStack,
        encoder: &mut PacketEncoder,
    ) -> Result<()> {
        table.write(encoder, Out::SetSlot, |out| {
            window(table, id as u8, out)?;
            if table.protocol >= V1_17_1 {
                self.revision.encode(&mut *out)?;
            }
            index.encode(&mut *out)?;
            stack(table, item, out)
        })
    }

    /// Where the mirror keeps a slot of a window.
    fn slot_mut(&mut self, id: u8, index: usize) -> Option<&mut ItemStack> {
        if id == 0 {
            return self.player.get_mut(index);
        }
        if id != self.id {
            return None;
        }
        if index < self.size {
            return self.container.get_mut(index);
        }
        let index = index - self.size + MAIN;
        self.player.get_mut(index).filter(|_| index < OFFHAND)
    }

    /// The place in the player's own window of a slot that the client cannot
    /// find: Valence counts the offhand as one of an open container, and still
    /// uses the numbers of a container that the client has just closed.
    fn misplaced(&self, id: i8, slot: i16) -> Option<usize> {
        let id = u8::try_from(id).ok().filter(|id| *id != 0)?;
        let index = usize::try_from(slot).ok()?;
        let own = |size: usize| Some(index.checked_sub(size)? + MAIN);
        if id == self.id {
            return own(self.size).filter(|own| *own >= OFFHAND);
        }
        let (_, size) = self.closed.filter(|(closed, _)| *closed == id)?;
        own(size)
    }

    /// Whether a client would fail over this slot, which its window lacks.
    pub fn lacks(&self, p: &ScreenHandlerSlotUpdateS2c<'_>) -> bool {
        p.window_id > 0
            && p.window_id as u8 == self.id
            && self.misplaced(p.window_id, p.slot_idx).is_some()
    }

    pub fn slot(
        &mut self,
        mut p: ScreenHandlerSlotUpdateS2c<'_>,
        encoder: &mut PacketEncoder,
    ) -> Result<()> {
        if let Some(index) = self.misplaced(p.window_id, p.slot_idx) {
            if index >= PLAYER_SLOTS {
                return Ok(());
            }
            (p.window_id, p.slot_idx) = (0, index as i16);
            if self.table.is_none() {
                encoder.append_packet(&p)?;
            }
        }
        self.revision = p.state_id;
        let item = p.slot_data.into_owned();
        if p.window_id == -1 {
            self.cursor = item;
            return match self.table {
                Some(table) => self.send_cursor(table, encoder),
                None => Ok(()),
            };
        }
        let index = usize::try_from(p.slot_idx).unwrap_or(usize::MAX);
        if let Some(slot) = self.slot_mut(p.window_id as u8, index) {
            slot.clone_from(&item);
        }
        match self.table {
            // 1.8 has no offhand slot to update.
            Some(table) if table.protocol == V1_8 && p.window_id == 0 && index >= OFFHAND => Ok(()),
            Some(table) => self.send_slot(table, p.window_id, p.slot_idx, &item, encoder),
            None => Ok(()),
        }
    }

    /// Reads a click in the format of an older or newer release.
    pub fn click(
        &mut self,
        body: &mut &[u8],
        encoder: &mut PacketEncoder,
    ) -> Result<Option<ClickSlotC2s<'static>>> {
        let Some(table) = self.table else {
            return Ok(None);
        };
        let id = read_window(table, body)?;
        let revision = if table.protocol >= V1_17_1 {
            VarInt::decode(body)?
        } else {
            self.revision
        };
        let index = i16::decode(body)?;
        let button = i8::decode(body)?;
        let transaction = if table.protocol < V1_17 {
            Some(i16::decode(body)?)
        } else {
            None
        };
        let mode = VarInt::decode(body)?.0;
        // The client's own idea of the result follows. The server already has the
        // authoritative stacks, so predict the canonical click from that state.
        let outcome = self.predict(id, index, button, mode);
        if let Some(transaction) = transaction {
            let accepted = !matches!(outcome, Outcome::Refused);
            table.write(encoder, Out::Transaction, |out| {
                id.encode(&mut *out)?;
                transaction.encode(&mut *out)?;
                accepted.encode(out)
            })?;
        }
        self.settle(outcome, revision, index, button, mode, encoder)
    }

    /// A 1.20.1 click. Its own account of a window with a container differs
    /// from what Valence accepts for the offhand key, for drags into a menu
    /// and for long shift-clicks, so those are predicted like all others.
    pub fn native_click(
        &mut self,
        packet: ClickSlotC2s<'_>,
        encoder: &mut PacketEncoder,
    ) -> Result<Option<ClickSlotC2s<'static>>> {
        let outcome = self.predict(
            packet.window_id,
            packet.slot_idx,
            packet.button,
            packet.mode as i32,
        );
        let mode = packet.mode as i32;
        self.settle(
            outcome,
            packet.state_id,
            packet.slot_idx,
            packet.button,
            mode,
            encoder,
        )
    }

    /// Follows a click in the player's own window that goes to Valence as it is.
    pub fn follow(&mut self, packet: &ClickSlotC2s<'_>) {
        for change in packet.slot_changes.iter() {
            if let Some(slot) = self.player.get_mut(change.idx as usize) {
                slot.clone_from(&change.stack);
            }
        }
        self.cursor.clone_from(&packet.carried_item);
    }

    fn predict(&mut self, id: u8, index: i16, button: i8, mode: i32) -> Outcome {
        if id != self.id {
            return Outcome::Refused;
        }
        let mut clicks = std::mem::take(&mut self.clicks);
        let window = Window {
            id,
            state: self.revision,
            size: self.size,
            chest: self.chest,
            slots: self.slots(id),
            cursor: &self.cursor,
        };
        let outcome = clicks.apply(&window, index, button, mode);
        self.clicks = clicks;
        outcome
    }

    fn settle(
        &mut self,
        outcome: Outcome,
        revision: VarInt,
        index: i16,
        button: i8,
        mode: i32,
        encoder: &mut PacketEncoder,
    ) -> Result<Option<ClickSlotC2s<'static>>> {
        let refused = matches!(outcome, Outcome::Refused);
        let packet = match outcome {
            Outcome::Packet(packet) => {
                for change in packet.slot_changes.iter() {
                    if let Some(slot) = self.slot_mut(packet.window_id, change.idx as usize) {
                        slot.clone_from(&change.stack);
                    }
                }
                self.cursor = packet.carried_item.clone();
                Some(packet)
            }
            _ => None,
        };
        let menu = !self.chest && usize::try_from(index).is_ok_and(|index| index < self.size);
        // A client that has not seen the latest change yet may show another
        // result than the server, a menu click is never what the client showed,
        // and Valence only tells other viewers about a chest.
        let drag_goes_on = mode == 5 && !refused;
        if refused || revision != self.revision || (!drag_goes_on && (menu || self.id != 0)) {
            self.send(self.id, encoder)?;
        }
        // The offhand key also moves an item the open window does not show.
        if self.id != 0 && mode == ClickMode::Hotbar as i32 && button == 40 {
            self.send(0, encoder)?;
        }
        Ok(packet)
    }
}

/// Window IDs are a single byte until 1.21.1.
fn window(table: &Table, id: u8, out: &mut Vec<u8>) -> Result<()> {
    if table.protocol < V1_21_2 {
        id.encode(out)
    } else {
        VarInt(id.into()).encode(out)
    }
}

pub(super) fn read_window(table: &Table, body: &mut &[u8]) -> Result<u8> {
    if table.protocol < V1_21_2 {
        u8::decode(body)
    } else {
        Ok(u8::try_from(VarInt::decode(body)?.0)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_table() -> impl Iterator<Item = &'static Table> {
        std::iter::once(&OLDEST).chain(Table::all())
    }

    fn click(table: &Table, index: i16, button: i8, mode: i32) -> Vec<u8> {
        let mut click = vec![0]; // Window 0 is the same byte in both encodings.
        if table.protocol >= V1_17_1 {
            VarInt(0).encode(&mut click).unwrap();
        }
        index.encode(&mut click).unwrap();
        button.encode(&mut click).unwrap();
        if table.protocol < V1_17 {
            1i16.encode(&mut click).unwrap();
        }
        VarInt(mode).encode(&mut click).unwrap();
        click
    }

    #[test]
    fn clicking_outside_the_window_drops_from_the_carried_stack() {
        for table in every_table() {
            for (button, left) in [(0i8, 0), (1, 15)] {
                let mut encoder = PacketEncoder::new();
                let mut windows = Windows::new(Some(table));
                windows.cursor = ItemStack::new(ItemKind::RedWool, 16, None);
                let packet = windows
                    .click(&mut click(table, -999, button, 0).as_slice(), &mut encoder)
                    .unwrap()
                    .expect("the click is accepted");
                assert_eq!(packet.slot_idx, -999);
                assert!(packet.slot_changes.is_empty());
                assert_eq!(packet.carried_item.count.max(0), left);
                assert_eq!(windows.cursor, packet.carried_item);
            }
        }
    }

    #[test]
    fn shift_click_and_number_keys_move_items_on_every_release() {
        for table in every_table() {
            let wool = ItemStack::new(ItemKind::RedWool, 16, None);
            let mut encoder = PacketEncoder::new();
            let mut windows = Windows::new(Some(table));
            windows.player[9] = wool.clone();
            for (index, button, mode, target) in [(9, 0, 1, 36), (36, 4, 2, 40)] {
                windows
                    .click(
                        &mut click(table, index, button, mode).as_slice(),
                        &mut encoder,
                    )
                    .unwrap()
                    .expect("the click is accepted");
                assert_eq!(windows.player[target], wool, "protocol {}", table.protocol);
                assert!(windows.player[index as usize].is_empty());
            }
        }
    }

    #[test]
    fn a_chest_move_reaches_the_inventory_behind_it() {
        let mut encoder = PacketEncoder::new();
        let mut windows = Windows::new(None);
        windows
            .open(
                OpenScreenS2c {
                    window_id: VarInt(3),
                    window_type:
                        valence::protocol::packets::play::open_screen_s2c::WindowType::Generic9x3,
                    window_title: Cow::Owned(super::super::super::clicks::chest_title("Chest")),
                },
                &mut encoder,
            )
            .unwrap();
        windows.container[0] = ItemStack::new(ItemKind::Diamond, 2, None);
        let native = ClickSlotC2s {
            window_id: 3,
            state_id: VarInt(0),
            slot_idx: 0,
            button: 0,
            mode: ClickMode::ShiftClick,
            slot_changes: Cow::Owned(Vec::new()),
            carried_item: ItemStack::EMPTY,
        };
        let packet = windows
            .native_click(native, &mut encoder)
            .unwrap()
            .expect("the move is accepted");
        assert_eq!(packet.slot_changes.len(), 2);
        assert_eq!(windows.player[44].count, 2);
        assert!(windows.container[0].is_empty());
    }
}
