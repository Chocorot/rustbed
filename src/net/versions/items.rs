use std::borrow::Cow;

use anyhow::{ensure, Result};
use valence::nbt::{Compound, List, Value};
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::{ClickMode, SlotChange};
use valence::protocol::packets::play::{ClickSlotC2s, InventoryS2c, ScreenHandlerSlotUpdateS2c};
use valence::protocol::{Decode, Encode, PacketEncoder, VarInt};

use super::super::legacy::inventory::{label, numbered, predict};
use super::config::encode_nbt;
use super::table::*;
use super::tables::{Out, ITEMS};

const SHOP_SLOTS: usize = 9;
const HOTBAR_END: usize = 45;
const OUTSIDE: i16 = -999;

fn id(table: &Table, kind: ItemKind) -> Option<i32> {
    let index = ITEMS.iter().position(|name| *name == kind.to_str())?;
    table.items.get(index).copied()
}

fn display(item: &ItemStack) -> Option<&Compound> {
    match item.nbt.as_ref()?.get("display")? {
        Value::Compound(display) => Some(display),
        _ => None,
    }
}

pub(super) fn stack(table: &Table, item: &ItemStack, out: &mut Vec<u8>) -> Result<()> {
    if table.protocol < V1_13 {
        return numbered(item, true, out);
    }
    let id = id(table, item.item).filter(|_| !item.is_empty());
    if table.protocol >= V1_20_5 {
        return components(table, id, item, out);
    }
    if table.protocol < V1_13_2 {
        // An ID of -1 is an empty slot.
        (id.unwrap_or(-1) as i16).encode(&mut *out)?;
        if id.is_none() {
            return Ok(());
        }
    } else {
        id.is_some().encode(&mut *out)?;
        let Some(id) = id else { return Ok(()) };
        VarInt(id).encode(&mut *out)?;
    }
    item.count.encode(&mut *out)?;
    match &item.nbt {
        None => 0u8.encode(out),
        Some(nbt) if table.protocol >= V1_20_2 => encode_nbt(nbt, out),
        Some(nbt) if table.protocol >= V1_14 => nbt.encode(out),
        Some(nbt) => plain_lore(nbt).encode(out),
    }
}

/// Item names became JSON in 1.13 and lore only followed in 1.14.
fn plain_lore(nbt: &Compound) -> Compound {
    let mut nbt = nbt.clone();
    if let Some(Value::Compound(display)) = nbt.get_mut("display") {
        if let Some(Value::List(List::String(lines))) = display.get_mut("Lore") {
            for line in lines {
                *line = label(line);
            }
        }
    }
    nbt
}

fn components(table: &Table, id: Option<i32>, item: &ItemStack, out: &mut Vec<u8>) -> Result<()> {
    let Some(id) = id else {
        return VarInt(0).encode(out);
    };
    let name = display(item).and_then(|display| match display.get("Name") {
        Some(Value::String(value)) => Some(value.as_str()),
        _ => None,
    });
    let lore = display(item).and_then(|display| match display.get("Lore") {
        Some(Value::List(List::String(values))) => Some(values),
        _ => None,
    });
    VarInt(i32::from(item.count)).encode(&mut *out)?;
    VarInt(id).encode(&mut *out)?;
    VarInt(i32::from(name.is_some()) + i32::from(lore.is_some())).encode(&mut *out)?;
    VarInt(0).encode(&mut *out)?; // No removed components.
    if let Some(name) = name {
        VarInt(table.custom_name).encode(&mut *out)?;
        table.text(&Text::text(label(name)), out)?;
    }
    if let Some(lore) = lore {
        VarInt(table.lore).encode(&mut *out)?;
        VarInt(lore.len() as i32).encode(&mut *out)?;
        for line in lore {
            table.text(&Text::text(label(line)), out)?;
        }
    }
    Ok(())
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

pub(super) struct Windows {
    table: &'static Table,
    id: u8,
    revision: VarInt,
    player: Vec<ItemStack>,
    shop: Vec<ItemStack>,
    cursor: ItemStack,
}

impl Windows {
    pub fn new(table: &'static Table) -> Self {
        Self {
            table,
            id: 0,
            revision: VarInt(0),
            player: Vec::new(),
            shop: Vec::new(),
            cursor: ItemStack::EMPTY,
        }
    }

    pub fn open(&self, id: u8, title: &Text, encoder: &mut PacketEncoder) -> Result<()> {
        self.table.write(encoder, Out::OpenWindow, |out| {
            if self.table.protocol < V1_14 {
                id.encode(&mut *out)?;
                "minecraft:container".encode(&mut *out)?;
                self.table.text(title, out)?;
                return (SHOP_SLOTS as u8).encode(out);
            }
            VarInt(id.into()).encode(&mut *out)?;
            VarInt(0).encode(&mut *out)?; // Skyforge uses a generic nine-slot shop.
            self.table.text(title, out)
        })
    }

    pub fn contents(&mut self, p: InventoryS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
        self.revision = p.state_id;
        self.cursor = p.carried_item.into_owned();
        if p.window_id == 0 {
            self.player = p.slots.into_owned();
        } else {
            self.id = p.window_id;
            self.shop = p.slots.iter().take(SHOP_SLOTS).cloned().collect();
        }
        self.send_contents(p.window_id, encoder)
    }

    fn send_contents(&self, id: u8, encoder: &mut PacketEncoder) -> Result<()> {
        let table = self.table;
        let items: Vec<_> = if id == 0 {
            self.player.iter().collect()
        } else {
            self.shop
                .iter()
                .chain(self.player.get(SHOP_SLOTS..HOTBAR_END).unwrap_or(&[]))
                .collect()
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
            self.send_cursor(encoder)?;
        }
        Ok(())
    }

    fn send_cursor(&self, encoder: &mut PacketEncoder) -> Result<()> {
        if self.table.protocol < V1_21_2 {
            return self.send_slot(-1, -1, &self.cursor, encoder);
        }
        self.table.write(encoder, Out::SetCursor, |out| {
            stack(self.table, &self.cursor, out)
        })
    }

    fn send_slot(
        &self,
        id: i8,
        index: i16,
        item: &ItemStack,
        encoder: &mut PacketEncoder,
    ) -> Result<()> {
        self.table.write(encoder, Out::SetSlot, |out| {
            window(self.table, id as u8, out)?;
            if self.table.protocol >= V1_17_1 {
                self.revision.encode(&mut *out)?;
            }
            index.encode(&mut *out)?;
            stack(self.table, item, out)
        })
    }

    pub fn slot(
        &mut self,
        p: ScreenHandlerSlotUpdateS2c<'_>,
        encoder: &mut PacketEncoder,
    ) -> Result<()> {
        self.revision = p.state_id;
        let index = p.slot_idx as usize;
        let item = p.slot_data.into_owned();
        if p.window_id == -1 {
            self.cursor = item;
            return self.send_cursor(encoder);
        }
        let storage = if p.window_id > 0 && index < SHOP_SLOTS {
            &mut self.shop
        } else {
            &mut self.player
        };
        if let Some(slot) = storage.get_mut(index) {
            *slot = item.clone();
        }
        self.send_slot(p.window_id, p.slot_idx, &item, encoder)
    }

    pub fn close(&mut self, id: u8) {
        if id == self.id {
            self.id = 0;
        }
    }

    pub fn click(
        &mut self,
        body: &mut &[u8],
        encoder: &mut PacketEncoder,
    ) -> Result<Option<ClickSlotC2s<'static>>> {
        let table = self.table;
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
        ensure!(index < 46, "invalid inventory slot");
        let click =
            if id == self.id && revision == self.revision && mode == 0 && (0..=1).contains(&button)
            {
                self.predicted(index, button)
            } else {
                None
            };
        if let Some(transaction) = transaction {
            table.write(encoder, Out::Transaction, |out| {
                id.encode(&mut *out)?;
                transaction.encode(&mut *out)?;
                click.is_some().encode(out)
            })?;
        }
        if click.is_none() {
            self.send_contents(self.id, encoder)?;
        }
        Ok(click)
    }

    fn predicted(&mut self, index: i16, button: i8) -> Option<ClickSlotC2s<'static>> {
        if index == OUTSIDE {
            // Valence drops the whole stack for either button, so a right click,
            // which should drop one item, is refused instead.
            if button != 0 || self.cursor.is_empty() {
                return None;
            }
            self.cursor = ItemStack::EMPTY;
            return Some(ClickSlotC2s {
                window_id: self.id,
                state_id: self.revision,
                slot_idx: index,
                button,
                mode: ClickMode::Click,
                slot_changes: Cow::Borrowed(&[]),
                carried_item: ItemStack::EMPTY,
            });
        }
        let shop_slot = self.id != 0 && (0..SHOP_SLOTS as i16).contains(&index);
        let storage = if shop_slot {
            &mut self.shop
        } else {
            &mut self.player
        };
        let slot = storage.get_mut(usize::try_from(index).ok()?)?;
        let (replacement, cursor) = predict(slot, &self.cursor, button);
        if !shop_slot {
            *slot = replacement.clone();
            self.cursor = cursor.clone();
        }
        Some(ClickSlotC2s {
            window_id: self.id,
            state_id: self.revision,
            slot_idx: index,
            button,
            mode: ClickMode::Click,
            slot_changes: Cow::Owned(vec![SlotChange {
                idx: index,
                stack: replacement,
            }]),
            carried_item: cursor,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicking_outside_the_window_drops_the_carried_stack() {
        for table in Table::all() {
            for (button, drops) in [(0i8, true), (1, false)] {
                let mut encoder = PacketEncoder::new();
                let mut windows = Windows::new(table);
                windows.player = vec![ItemStack::EMPTY; 46];
                windows.cursor = ItemStack::new(ItemKind::RedWool, 16, None);

                let mut click = vec![0]; // Window 0 is the same byte in both encodings.
                if table.protocol >= V1_17_1 {
                    VarInt(0).encode(&mut click).unwrap();
                }
                OUTSIDE.encode(&mut click).unwrap();
                button.encode(&mut click).unwrap();
                if table.protocol < V1_17 {
                    1i16.encode(&mut click).unwrap();
                }
                VarInt(0).encode(&mut click).unwrap();

                let translated = windows.click(&mut click.as_slice(), &mut encoder).unwrap();
                assert_eq!(translated.is_some(), drops, "protocol {}", table.protocol);
                assert_eq!(windows.cursor.is_empty(), drops);
                if let Some(packet) = translated {
                    assert_eq!(packet.slot_idx, OUTSIDE);
                    assert!(packet.slot_changes.is_empty() && packet.carried_item.is_empty());
                }
            }
        }
    }
}
