use std::borrow::Cow;

use anyhow::Result;
use valence::nbt::{Compound, List, Value};
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::{ClickMode, SlotChange};
use valence::protocol::packets::play::{ClickSlotC2s, InventoryS2c, ScreenHandlerSlotUpdateS2c};
use valence::protocol::{Decode, Encode, PacketEncoder, VarInt};

use super::super::write;

const SHOP_SLOTS: usize = 9;

pub(super) fn slot(stack: &ItemStack, out: &mut Vec<u8>) -> Result<()> {
    numbered(stack, false, out)
}

/// Writes an item with the numeric IDs used until 1.12.2. Shields need 1.9.
pub(in crate::net) fn numbered(stack: &ItemStack, shields: bool, out: &mut Vec<u8>) -> Result<()> {
    let (id, damage): (i16, i16) = match stack.item {
        ItemKind::RedWool => (35, 14),
        ItemKind::BlueWool => (35, 11),
        ItemKind::LimeWool => (35, 5),
        ItemKind::YellowWool => (35, 4),
        ItemKind::CyanWool => (35, 9),
        ItemKind::WhiteWool => (35, 0),
        ItemKind::PinkWool => (35, 6),
        ItemKind::GrayWool => (35, 7),
        ItemKind::OakPlanks => (5, 0),
        ItemKind::Obsidian => (49, 0),
        ItemKind::Furnace => (61, 0),
        ItemKind::IronSword => (267, 0),
        ItemKind::WoodenSword => (268, 0),
        ItemKind::WoodenPickaxe => (270, 0),
        ItemKind::StoneSword => (272, 0),
        ItemKind::DiamondPickaxe => (278, 0),
        ItemKind::Diamond => (264, 0),
        ItemKind::IronIngot => (265, 0),
        ItemKind::GoldIngot => (266, 0),
        ItemKind::Shears => (359, 0),
        ItemKind::Emerald => (388, 0),
        ItemKind::Terracotta => (172, 0),
        ItemKind::Shield if shields => (442, 0),
        _ => return (-1i16).encode(out),
    };
    if stack.is_empty() {
        return (-1i16).encode(out);
    }
    id.encode(&mut *out)?;
    stack.count.encode(&mut *out)?;
    damage.encode(&mut *out)?;
    match &stack.nbt {
        Some(nbt) => plain_names(nbt).encode(out),
        None => 0u8.encode(out),
    }
}

/// Turns the JSON text used for item names since 1.13 into plain text with
/// formatting codes.
pub(in crate::net) fn label(value: &str) -> String {
    serde_json::from_str::<Text>(value)
        .map_or_else(|_| value.to_owned(), |text| text.to_legacy_lossy())
}

/// Older clients show JSON names as they are written, so send plain text.
fn plain_names(nbt: &Compound) -> Compound {
    let mut nbt = nbt.clone();
    if let Some(Value::Compound(display)) = nbt.get_mut("display") {
        if let Some(Value::String(name)) = display.get_mut("Name") {
            *name = label(name);
        }
        if let Some(Value::List(List::String(lines))) = display.get_mut("Lore") {
            for line in lines {
                *line = label(line);
            }
        }
    }
    nbt
}

#[derive(Default)]
pub(super) struct Container {
    id: u8,
    state: VarInt,
    slots: Vec<ItemStack>,
    player_slots: Vec<ItemStack>,
    cursor: ItemStack,
}

impl Container {
    pub fn contents(&mut self, packet: InventoryS2c<'_>) {
        self.state = packet.state_id;
        self.cursor = packet.carried_item.into_owned();
        if packet.window_id == 0 {
            self.player_slots = packet.slots.into_owned();
            if self.id == 0 {
                self.slots.clone_from(&self.player_slots);
            } else if let (Some(shop), Some(player)) = (
                self.slots.get_mut(SHOP_SLOTS..45),
                self.player_slots.get(SHOP_SLOTS..45),
            ) {
                shop.clone_from_slice(player);
            }
            return;
        }
        self.id = packet.window_id;
        self.slots = packet.slots.into_owned();
        // Valence sends the nine shop slots on a full inventory update and
        // sends changes in the player's main inventory as separate packets.
        if self.slots.len() == SHOP_SLOTS {
            self.slots.extend((SHOP_SLOTS..45).map(|slot| {
                self.player_slots
                    .get(slot)
                    .cloned()
                    .unwrap_or(ItemStack::EMPTY)
            }));
        }
    }

    pub fn close(&mut self, id: u8) {
        if id == 0 || self.id != id {
            return;
        }
        // The nine shop slots are followed by the player's main inventory
        // and hotbar. Their slot indices match the player's own window.
        if let (Some(player), Some(shop_window)) = (
            self.player_slots.get_mut(SHOP_SLOTS..45),
            self.slots.get(SHOP_SLOTS..45),
        ) {
            player.clone_from_slice(shop_window);
        }
        self.id = 0;
        self.slots.clone_from(&self.player_slots);
    }

    pub fn window_items(&self, encoder: &mut PacketEncoder) -> Result<()> {
        let count = if self.id == 0 {
            self.slots.len().min(45)
        } else {
            self.slots.len()
        };
        write(encoder, 0x30, |out| {
            self.id.encode(&mut *out)?;
            (count as i16).encode(&mut *out)?;
            for item in &self.slots[..count] {
                slot(item, out)?;
            }
            Ok(())
        })?;
        self.cursor_update(encoder)
    }

    fn cursor_update(&self, encoder: &mut PacketEncoder) -> Result<()> {
        write(encoder, 0x2f, |out| {
            (-1i8).encode(&mut *out)?;
            (-1i16).encode(&mut *out)?;
            slot(&self.cursor, out)
        })
    }

    pub fn update(
        &mut self,
        packet: ScreenHandlerSlotUpdateS2c<'_>,
        encoder: &mut PacketEncoder,
    ) -> Result<()> {
        self.state = packet.state_id;
        if packet.window_id == -1 && packet.slot_idx == -1 {
            self.cursor = packet.slot_data.into_owned();
            return self.cursor_update(encoder);
        }
        if packet.window_id == 0 && packet.slot_idx == 45 {
            return Ok(());
        }
        let index = packet.slot_idx as usize;
        if packet.window_id == 0
            || (packet.window_id as u8 == self.id && (SHOP_SLOTS..45).contains(&index))
        {
            if let Some(slot) = self.player_slots.get_mut(index) {
                *slot = packet.slot_data.clone().into_owned();
            }
        }
        if packet.window_id as u8 == self.id && index < self.slots.len() {
            self.slots[index] = packet.slot_data.clone().into_owned();
        }
        write(encoder, 0x2f, |out| {
            packet.window_id.encode(&mut *out)?;
            packet.slot_idx.encode(&mut *out)?;
            slot(&packet.slot_data, out)
        })
    }

    pub fn click(
        &mut self,
        body: &mut &[u8],
        encoder: &mut PacketEncoder,
    ) -> Result<Option<ClickSlotC2s<'static>>> {
        let window_id = u8::decode(body)?;
        let index = i16::decode(body)?;
        let button = i8::decode(body)?;
        let transaction = i16::decode(body)?;
        let mode = u8::decode(body)?;

        // Legacy clients predict slot and cursor changes locally. Build the modern
        // click from the last container state sent by Valence.
        let click = if window_id == self.id {
            self.predicted_click(index, button, mode)
        } else {
            None
        };
        write(encoder, 0x32, |out| {
            window_id.encode(&mut *out)?;
            transaction.encode(&mut *out)?;
            click.is_some().encode(out)
        })?;
        if let Some(packet) = &click {
            if self.id == 0 || index >= SHOP_SLOTS as i16 || index == -999 {
                for change in packet.slot_changes.iter() {
                    let index = change.idx as usize;
                    self.slots[index] = change.stack.clone();
                    if let Some(slot) = self.player_slots.get_mut(index) {
                        *slot = change.stack.clone();
                    }
                }
                self.cursor = packet.carried_item.clone();
            }
        } else {
            self.window_items(encoder)?;
        }
        Ok(click)
    }

    fn predicted_click(&self, index: i16, button: i8, mode: u8) -> Option<ClickSlotC2s<'static>> {
        if !matches!(button, 0 | 1) {
            return None;
        }
        let click_mode = match mode {
            0 => ClickMode::Click,
            _ => return None,
        };
        if index == -999 && !self.cursor.is_empty() {
            let mut carried = self.cursor.clone();
            if button == 0 || carried.count == 1 {
                carried = ItemStack::EMPTY;
            } else {
                carried.count -= 1;
            }
            return Some(ClickSlotC2s {
                window_id: self.id,
                state_id: self.state,
                slot_idx: index,
                button,
                mode: click_mode,
                slot_changes: Cow::Borrowed(&[]),
                carried_item: carried,
            });
        }
        if self.id == 0 && index >= 45 {
            return None;
        }
        let stack = self.slots.get(index as usize)?;
        let (item, cursor) = predict(stack, &self.cursor, button);
        Some(ClickSlotC2s {
            window_id: self.id,
            state_id: self.state,
            slot_idx: index,
            button,
            mode: click_mode,
            slot_changes: Cow::Owned(vec![SlotChange {
                idx: index,
                stack: item,
            }]),
            carried_item: cursor,
        })
    }
}

pub(in crate::net) fn predict(
    stack: &ItemStack,
    cursor: &ItemStack,
    button: i8,
) -> (ItemStack, ItemStack) {
    let same_item = stack.item == cursor.item && stack.nbt == cursor.nbt;
    if cursor.is_empty() {
        let amount = if button == 0 {
            stack.count
        } else {
            (stack.count + 1) / 2
        };
        (count(stack, stack.count - amount), count(stack, amount))
    } else if stack.is_empty() || same_item {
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

fn count(stack: &ItemStack, amount: i8) -> ItemStack {
    if amount <= 0 {
        ItemStack::EMPTY
    } else {
        let mut stack = stack.clone();
        stack.count = amount;
        stack
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_names_and_prices_are_plain_text() {
        let mut display = Compound::new();
        display.insert("Name", r#"{"text":"16 Team Wool","italic":false}"#);
        display.insert(
            "Lore",
            List::String(vec![r#"{"text":"4 iron","italic":false}"#.into()]),
        );
        let mut nbt = Compound::new();
        nbt.insert("display", display);

        let Some(Value::Compound(display)) = plain_names(&nbt).remove("display") else {
            panic!("display is kept");
        };
        assert!(
            matches!(display.get("Name"), Some(Value::String(name)) if name.ends_with("16 Team Wool"))
        );
        assert!(
            matches!(display.get("Lore"), Some(Value::List(List::String(lines))) if lines[0].ends_with("4 iron") && !lines[0].contains('{'))
        );
    }

    #[test]
    fn closing_a_shop_transfers_the_latest_hotbar_to_the_player_window() {
        let mut container = Container::default();
        let mut encoder = PacketEncoder::new();
        container.contents(InventoryS2c {
            window_id: 0,
            state_id: VarInt(2),
            slots: Cow::Owned(vec![ItemStack::EMPTY; 46]),
            carried_item: Cow::Owned(ItemStack::EMPTY),
        });
        container.contents(InventoryS2c {
            window_id: 1,
            state_id: VarInt(3),
            slots: Cow::Owned(vec![ItemStack::EMPTY; SHOP_SLOTS]),
            carried_item: Cow::Owned(ItemStack::EMPTY),
        });
        let wool = ItemStack::new(ItemKind::RedWool, 16, None);
        container
            .update(
                ScreenHandlerSlotUpdateS2c {
                    window_id: 1,
                    state_id: VarInt(4),
                    slot_idx: 39,
                    slot_data: Cow::Borrowed(&wool),
                },
                &mut encoder,
            )
            .unwrap();
        container.close(1);

        let mut click = Vec::new();
        0u8.encode(&mut click).unwrap();
        39i16.encode(&mut click).unwrap();
        0i8.encode(&mut click).unwrap();
        1i16.encode(&mut click).unwrap();
        0u8.encode(&mut click).unwrap();
        let translated = container
            .click(&mut click.as_slice(), &mut encoder)
            .unwrap()
            .unwrap();
        assert_eq!(translated.carried_item, wool);
        assert_eq!(translated.state_id, VarInt(4));
        assert!(container.slots[39].is_empty());
    }
}
