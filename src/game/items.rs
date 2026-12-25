//! What players carry: the starting kit, swords, and inventory arithmetic.

use valence::nbt::compound;
use valence::prelude::*;

use super::player::PlayerQueryItem;
use crate::arena::TeamColor;
use crate::config::{Currency, Gameplay};

pub const TOOL_SLOT: u16 = 36;
pub const OFF_HAND: u16 = 45;
/// The key of the tag that marks a special item.
const TAG: &str = "rustbed";

pub fn sword_damage(gameplay: &Gameplay, item: ItemKind) -> f32 {
    let combat = &gameplay.combat;
    match item {
        ItemKind::WoodenSword => combat.wooden_sword_damage,
        ItemKind::StoneSword => combat.stone_sword_damage,
        ItemKind::IronSword => combat.iron_sword_damage,
        _ => combat.fist_damage,
    }
}

pub fn is_sword(item: ItemKind) -> bool {
    matches!(
        item,
        ItemKind::WoodenSword | ItemKind::StoneSword | ItemKind::IronSword
    )
}

/// The block that an item places.
pub fn placed_block(item: ItemKind) -> Option<BlockState> {
    match item {
        ItemKind::Terracotta => Some(BlockState::TERRACOTTA),
        ItemKind::OakPlanks => Some(BlockState::OAK_PLANKS),
        ItemKind::Obsidian => Some(BlockState::OBSIDIAN),
        _ => TeamColor::ALL
            .into_iter()
            .map(TeamColor::wool)
            .find_map(|(wool, block)| (wool == item).then_some(block)),
    }
}

pub fn currency(currency: Currency) -> ItemKind {
    match currency {
        Currency::Iron => ItemKind::IronIngot,
        Currency::Gold => ItemKind::GoldIngot,
        Currency::Diamond => ItemKind::Diamond,
        Currency::Emerald => ItemKind::Emerald,
    }
}

/// An item that is told apart from others of its kind.
#[allow(dead_code)] // For items with an action of their own.
pub fn tagged(kind: ItemKind, count: i8, tag: &str) -> ItemStack {
    ItemStack::new(kind, count, Some(compound!(TAG => tag.to_owned())))
}

#[allow(dead_code)] // For items with an action of their own.
pub fn tag(stack: &ItemStack) -> Option<&str> {
    match stack.nbt.as_ref()?.get(TAG)? {
        valence::nbt::Value::String(tag) => Some(tag),
        _ => None,
    }
}

/// The level of an enchantment, by its name without `minecraft:`. 0 without.
#[allow(dead_code)] // For bows, tools and the knockback stick.
pub fn enchantment(stack: &ItemStack, name: &str) -> i32 {
    use valence::nbt::{List, Value};
    let listed = stack.nbt.as_ref().and_then(|nbt| nbt.get("Enchantments"));
    let Some(Value::List(List::Compound(entries))) = listed else {
        return 0;
    };
    let level = entries.iter().find_map(|entry| {
        let Some(Value::String(id)) = entry.get("id") else {
            return None;
        };
        if id.strip_prefix("minecraft:").unwrap_or(id) != name {
            return None;
        }
        match entry.get("lvl") {
            Some(Value::Short(level)) => Some(i32::from(*level)),
            Some(Value::Int(level)) => Some(*level),
            _ => None,
        }
    });
    level.unwrap_or(0)
}

pub fn clear(entry: &mut PlayerQueryItem) {
    for slot in 0..entry.inventory.slot_count() {
        entry.inventory.set_slot(slot, ItemStack::EMPTY);
    }
    entry.inventory.changed = u64::MAX; // Send all slots, whatever the client has.
    entry.cursor.0 = ItemStack::EMPTY;
}

/// The items that every life starts with.
pub fn starting_kit(entry: &mut PlayerQueryItem) {
    entry
        .inventory
        .set_slot(TOOL_SLOT, ItemStack::new(ItemKind::WoodenSword, 1, None));
    entry
        .inventory
        .set_slot(OFF_HAND, ItemStack::new(ItemKind::Shield, 1, None));
    entry.held.set_slot(TOOL_SLOT);
}

pub fn balance(inventory: &Inventory, kind: ItemKind) -> u16 {
    (0..inventory.slot_count())
        .map(|slot| inventory.slot(slot))
        .filter(|stack| stack.item == kind)
        .map(|stack| stack.count.max(0) as u16)
        .sum()
}

pub fn spend(inventory: &mut Inventory, kind: ItemKind, mut amount: i8) {
    for slot in 0..inventory.slot_count() {
        let stack = inventory.slot(slot);
        if stack.item != kind {
            continue;
        }
        let spent = stack.count.min(amount);
        let remaining = stack.count - spent;
        if remaining == 0 {
            inventory.set_slot(slot, ItemStack::EMPTY);
        } else {
            inventory.set_slot_amount(slot, remaining);
        }
        amount -= spent;
        if amount == 0 {
            break;
        }
    }
}

/// The slots that new items go to, in order of preference.
pub fn storage() -> impl Iterator<Item = u16> {
    (36..=44).chain(9..36)
}

pub fn room(inventory: &Inventory, kind: ItemKind) -> i32 {
    storage()
        .map(|slot| i32::from(fits(inventory.slot(slot), kind)))
        .sum()
}

/// How many more items of a kind fit on a stack.
fn fits(stack: &ItemStack, kind: ItemKind) -> i8 {
    if stack.is_empty() {
        kind.max_stack()
    } else if stack.item == kind && stack.nbt.is_none() {
        (kind.max_stack() - stack.count).max(0)
    } else {
        0
    }
}

/// Adds items to stacks of the same kind first, then to free slots. Returns how
/// many did not fit.
pub fn store(inventory: &mut Inventory, kind: ItemKind, mut count: i8) -> i8 {
    for free in [false, true] {
        for slot in storage() {
            let stack = inventory.slot(slot);
            let amount = fits(stack, kind).min(count);
            if amount > 0 && stack.is_empty() == free {
                let total = stack.count.max(0) + amount;
                inventory.set_slot(slot, ItemStack::new(kind, total, None));
                count -= amount;
            }
        }
    }
    count
}

/// Items that do something when used get their systems here.
pub(super) fn plugin(_app: &mut App) {}
