use std::borrow::Cow;

use anyhow::{ensure, Result};
use valence::nbt::{List, Value};
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::{ClickMode, SlotChange};
use valence::protocol::packets::play::{ClickSlotC2s, InventoryS2c, ScreenHandlerSlotUpdateS2c};
use valence::protocol::{Decode, Encode, PacketEncoder, VarInt};

use super::super::{
    legacy::inventory::{label, predict},
    write,
};
use super::ids::play_out;

const SHOP_SLOTS: usize = 9;
const HOTBAR_END: usize = 45;

fn id(kind: ItemKind) -> Option<i32> {
    Some(match kind {
        ItemKind::RedWool => 276,
        ItemKind::BlueWool => 273,
        ItemKind::LimeWool => 267,
        ItemKind::YellowWool => 266,
        ItemKind::CyanWool => 271,
        ItemKind::WhiteWool => 262,
        ItemKind::PinkWool => 268,
        ItemKind::GrayWool => 269,
        ItemKind::OakPlanks => 75,
        ItemKind::Obsidian => 406,
        ItemKind::Furnace => 419,
        ItemKind::IronSword => 1068,
        ItemKind::WoodenSword => 1048,
        ItemKind::WoodenPickaxe => 1050,
        ItemKind::StoneSword => 1058,
        ItemKind::DiamondPickaxe => 1075,
        ItemKind::Diamond => 1035,
        ItemKind::IronIngot => 1041,
        ItemKind::GoldIngot => 1045,
        ItemKind::Shears => 1279,
        ItemKind::Emerald => 1036,
        ItemKind::Terracotta => 613,
        ItemKind::Shield => 1471,
        _ => return None,
    })
}

fn literal(text: &str, out: &mut Vec<u8>) -> Result<()> {
    super::text(&Text::text(text.to_owned()), out)
}

pub(super) fn stack(item: &ItemStack, out: &mut Vec<u8>) -> Result<()> {
    let Some(id) = id(item.item).filter(|_| !item.is_empty()) else {
        return VarInt(0).encode(out);
    };
    let display = item
        .nbt
        .as_ref()
        .and_then(|nbt| nbt.get("display"))
        .and_then(|value| match value {
            Value::Compound(display) => Some(display),
            _ => None,
        });
    let name = display.and_then(|display| match display.get("Name") {
        Some(Value::String(value)) => Some(value.as_str()),
        _ => None,
    });
    let lore = display.and_then(|display| match display.get("Lore") {
        Some(Value::List(List::String(values))) => Some(values),
        _ => None,
    });
    VarInt(i32::from(item.count)).encode(&mut *out)?;
    VarInt(id).encode(&mut *out)?;
    VarInt(i32::from(name.is_some()) + i32::from(lore.is_some())).encode(&mut *out)?;
    VarInt(0).encode(&mut *out)?;
    if let Some(name) = name {
        VarInt(6).encode(&mut *out)?;
        literal(&label(name), out)?;
    }
    if let Some(lore) = lore {
        VarInt(11).encode(&mut *out)?;
        VarInt(lore.len() as i32).encode(&mut *out)?;
        for line in lore {
            literal(&label(line), out)?;
        }
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Windows {
    id: u8,
    revision: VarInt,
    player: Vec<ItemStack>,
    shop: Vec<ItemStack>,
    cursor: ItemStack,
}

impl Windows {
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
        write(encoder, play_out::CONTAINER_SET_CONTENT, |out| {
            VarInt(i32::from(id)).encode(&mut *out)?;
            self.revision.encode(&mut *out)?;
            let items: Vec<_> = if id == 0 {
                self.player.iter().collect()
            } else {
                self.shop
                    .iter()
                    .chain(self.player.get(SHOP_SLOTS..HOTBAR_END).unwrap_or(&[]))
                    .collect()
            };
            VarInt(items.len() as i32).encode(&mut *out)?;
            for item in items {
                stack(item, out)?;
            }
            stack(&self.cursor, out)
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
            return write(encoder, play_out::SET_CURSOR_ITEM, |out| {
                stack(&self.cursor, out)
            });
        }
        let storage = if p.window_id > 0 && index < SHOP_SLOTS {
            &mut self.shop
        } else {
            &mut self.player
        };
        if let Some(slot) = storage.get_mut(index) {
            *slot = item.clone();
        }
        write(encoder, play_out::CONTAINER_SET_SLOT, |out| {
            VarInt(i32::from(p.window_id)).encode(&mut *out)?;
            p.state_id.encode(&mut *out)?;
            p.slot_idx.encode(&mut *out)?;
            stack(&item, out)
        })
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
        let id = u8::try_from(VarInt::decode(body)?.0)?;
        let revision = VarInt::decode(body)?;
        let index = i16::decode(body)?;
        let button = i8::decode(body)?;
        let mode = VarInt::decode(body)?.0;
        // 26.4.1 supplies item hashes here. The server already has the full
        // authoritative stack, so predict the canonical click from that state.
        let _hash_count = VarInt::decode(body)?;
        if id != self.id || revision != self.revision || mode != 0 || !(0..=1).contains(&button) {
            self.send_contents(self.id, encoder)?;
            return Ok(None);
        }
        let shop_slot = id != 0 && (0..SHOP_SLOTS as i16).contains(&index);
        ensure!(index < 46, "invalid inventory slot");
        let slot = if shop_slot {
            self.shop.get_mut(index as usize)
        } else {
            self.player.get_mut(index as usize)
        };
        let Some(slot) = slot else {
            self.send_contents(self.id, encoder)?;
            return Ok(None);
        };
        let (replacement, cursor) = predict(slot, &self.cursor, button);
        if !shop_slot {
            *slot = replacement.clone();
            self.cursor = cursor.clone();
        }
        Ok(Some(ClickSlotC2s {
            window_id: id,
            state_id: revision,
            slot_idx: index,
            button,
            mode: ClickMode::Click,
            slot_changes: Cow::Owned(vec![SlotChange {
                idx: index,
                stack: replacement,
            }]),
            carried_item: cursor,
        }))
    }
}
