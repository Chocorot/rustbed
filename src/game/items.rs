//! What players carry: inventory arithmetic, the NBT of special items, and the
//! gear that a player keeps for a whole match.
//!
//! Armor, tools and the wooden sword are "bound". They are never moved by
//! hand for good: `outfit` puts the player's inventory back in order, so a bound
//! item that was taken off, stored or thrown away is simply made again.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};
use valence::nbt::{compound, Compound, List, Value};
use valence::prelude::bevy_ecs::change_detection::DetectChangesMut;
use valence::prelude::*;
use valence::protocol::packets::play::InventoryS2c;
use valence::protocol::{VarInt, WritePacket};

use super::matches::{Match, MatchId};
use super::player::{Life, Player, PlayerQueryItem};
use super::signals::{PlayerDied, PlayerRespawned};
use super::upgrades::Upgrades;
use super::GameSet;
use crate::arena::TeamColor;
use crate::config::{Currency, Gameplay};

pub const TOOL_SLOT: u16 = 36;
pub const OFF_HAND: u16 = 45;
/// The key of the tag that marks a special item.
const TAG: &str = "rustbed";
/// The tag of an item that a player cannot part with.
const BOUND: &str = "bound";
/// Attribute lines and "Unbreakable" are left out of tooltips.
const HIDE: i32 = 2 | 4;

/// Where the main inventory starts.
const MAIN: u16 = 9;
const ARMOR_SLOTS: std::ops::RangeInclusive<u16> = 5..=8;

pub fn sword_damage(gameplay: &Gameplay, item: ItemKind) -> f32 {
    let combat = &gameplay.combat;
    match item {
        ItemKind::WoodenSword => combat.wooden_sword_damage,
        ItemKind::StoneSword => combat.stone_sword_damage,
        ItemKind::IronSword => combat.iron_sword_damage,
        ItemKind::DiamondSword => combat.diamond_sword_damage,
        _ => combat.fist_damage,
    }
}

pub fn is_sword(item: ItemKind) -> bool {
    matches!(
        item,
        ItemKind::WoodenSword | ItemKind::StoneSword | ItemKind::IronSword | ItemKind::DiamondSword
    )
}

/// Glass in the color of a team.
pub fn glass(color: TeamColor) -> (ItemKind, BlockState) {
    match color {
        TeamColor::Red => (ItemKind::RedStainedGlass, BlockState::RED_STAINED_GLASS),
        TeamColor::Blue => (ItemKind::BlueStainedGlass, BlockState::BLUE_STAINED_GLASS),
        TeamColor::Green => (ItemKind::LimeStainedGlass, BlockState::LIME_STAINED_GLASS),
        TeamColor::Yellow => (
            ItemKind::YellowStainedGlass,
            BlockState::YELLOW_STAINED_GLASS,
        ),
        TeamColor::Aqua => (ItemKind::CyanStainedGlass, BlockState::CYAN_STAINED_GLASS),
        TeamColor::White => (ItemKind::WhiteStainedGlass, BlockState::WHITE_STAINED_GLASS),
        TeamColor::Pink => (ItemKind::PinkStainedGlass, BlockState::PINK_STAINED_GLASS),
        TeamColor::Gray => (ItemKind::GrayStainedGlass, BlockState::GRAY_STAINED_GLASS),
    }
}

/// The block that an item places. These are whole blocks that every release
/// has, and that do not fall, melt or change how players move.
pub fn placed_block(item: ItemKind) -> Option<BlockState> {
    let name = item.to_str();
    let known = match name {
        "ladder" | "sponge" | "obsidian" | "end_stone" | "glass" | "terracotta" => true,
        "stone" | "granite" | "polished_granite" | "diorite" | "polished_diorite" => true,
        "andesite" | "polished_andesite" | "cobblestone" | "mossy_cobblestone" => true,
        "stone_bricks" | "mossy_stone_bricks" | "cracked_stone_bricks" => true,
        "chiseled_stone_bricks" | "bricks" | "nether_bricks" | "netherrack" => true,
        "sandstone" | "chiseled_sandstone" | "red_sandstone" | "chiseled_red_sandstone" => true,
        "quartz_block" | "prismarine" | "prismarine_bricks" | "dark_prismarine" => true,
        "sea_lantern" | "glowstone" | "bookshelf" | "dirt" | "coarse_dirt" | "clay" => true,
        "coal_block" | "iron_block" | "gold_block" | "diamond_block" => true,
        "emerald_block" | "lapis_block" | "redstone_block" => true,
        _ => {
            let old_wood = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak"];
            let wood = name
                .strip_suffix("_planks")
                .or_else(|| name.strip_suffix("_log"));
            wood.is_some_and(|wood| old_wood.contains(&wood))
                || name.ends_with("_wool")
                || name.ends_with("_stained_glass")
                || (name.ends_with("_terracotta") && !name.ends_with("_glazed_terracotta"))
        }
    };
    let block = BlockKind::from_item_kind(item).filter(|_| known)?;
    Some(block.to_state())
}

/// Whether the shop can sell an item as it is: a block, something with a use,
/// or a plain thing to carry that every release has.
pub fn sellable(item: ItemKind) -> bool {
    let name = item.to_str();
    let tool = ["_pickaxe", "_axe", "_shovel"]
        .iter()
        .find_map(|end| name.strip_suffix(end));
    placed_block(item).is_some()
        || tool.is_some_and(|of| ["wooden", "stone", "iron", "golden", "diamond"].contains(&of))
        || (is_sword(item) && item != ItemKind::WoodenSword)
        || matches!(
            item,
            ItemKind::Bow
                | ItemKind::Arrow
                | ItemKind::GoldenApple
                | ItemKind::Tnt
                | ItemKind::EnderPearl
                | ItemKind::WaterBucket
                | ItemKind::IronIngot
                | ItemKind::GoldIngot
                | ItemKind::Diamond
                | ItemKind::Emerald
                | ItemKind::Stick
                | ItemKind::BlazeRod
                | ItemKind::Bone
                | ItemKind::Feather
                | ItemKind::Leather
                | ItemKind::SlimeBall
                | ItemKind::String
                | ItemKind::Paper
                | ItemKind::Flint
                | ItemKind::Coal
                | ItemKind::Clock
        )
}

/// Turns a block the way it was placed. A ladder hangs on the side of a block,
/// so it cannot go on top of one or below it.
pub fn facing(block: BlockState, face: Direction) -> Option<BlockState> {
    if block != BlockState::LADDER {
        return Some(block);
    }
    let facing = match face {
        Direction::North => PropValue::North,
        Direction::South => PropValue::South,
        Direction::West => PropValue::West,
        Direction::East => PropValue::East,
        Direction::Up | Direction::Down => return None,
    };
    Some(block.set(PropName::Facing, facing))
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
pub fn tagged(kind: ItemKind, count: i8, tag: &str) -> ItemStack {
    ItemStack::new(kind, count, Some(compound!(TAG => tag.to_owned())))
}

pub fn tag(stack: &ItemStack) -> Option<&str> {
    match stack.nbt.as_ref()?.get(TAG)? {
        Value::String(tag) => Some(tag),
        _ => None,
    }
}

/// Whether the item belongs to the player's gear for good.
pub fn bound(stack: &ItemStack) -> bool {
    !stack.is_empty() && tag(stack) == Some(BOUND)
}

fn nbt_mut(stack: &mut ItemStack) -> &mut Compound {
    stack.nbt.get_or_insert_with(Compound::new)
}

/// A name or lore line as the JSON that clients read, in plain upright letters.
pub fn json(text: &str, color: &str) -> String {
    serde_json::json!({ "text": text, "color": color, "italic": false }).to_string()
}

/// Gives an item a name and lore lines of its own.
pub fn label(stack: &mut ItemStack, name: String, lore: Vec<String>) {
    let mut display = match nbt_mut(stack).remove("display") {
        Some(Value::Compound(display)) => display,
        _ => Compound::new(),
    };
    display.insert("Name", name);
    if !lore.is_empty() {
        display.insert("Lore", List::String(lore));
    }
    nbt_mut(stack).insert("display", display);
}

/// The level of an enchantment, by its name without `minecraft:`. 0 without.
pub fn enchantment(stack: &ItemStack, name: &str) -> i32 {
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

/// Adds, changes or, at level 0, removes an enchantment.
pub fn enchant(stack: &mut ItemStack, name: &str, level: i16) {
    if enchantment(stack, name) == i32::from(level) {
        return;
    }
    let mut entries = match nbt_mut(stack).remove("Enchantments") {
        Some(Value::List(List::Compound(entries))) => entries,
        _ => Vec::new(),
    };
    let id = format!("minecraft:{name}");
    entries.retain(|entry| entry.get("id") != Some(&Value::String(id.clone())));
    if level > 0 {
        let mut entry = Compound::new();
        entry.insert("id", id);
        entry.insert("lvl", level);
        entries.push(entry);
    }
    if !entries.is_empty() {
        nbt_mut(stack).insert("Enchantments", List::Compound(entries));
    }
    if stack.nbt.as_ref().is_some_and(Compound::is_empty) {
        stack.nbt = None;
    }
}

/// Makes a tool or piece of armor that never wears out and shows no numbers.
pub fn unbreakable(mut stack: ItemStack) -> ItemStack {
    nbt_mut(&mut stack).insert("Unbreakable", 1i8);
    nbt_mut(&mut stack).insert("HideFlags", HIDE);
    stack
}

fn bind(mut stack: ItemStack) -> ItemStack {
    nbt_mut(&mut stack).insert(TAG, BOUND);
    unbreakable(stack)
}

/// What a player wears on the legs and feet. Helmet and chestplate are always
/// leather in the team's color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Armor {
    #[default]
    Leather,
    Chain,
    Iron,
    Diamond,
}

impl Armor {
    pub fn leggings_and_boots(self) -> [ItemKind; 2] {
        match self {
            Self::Leather => [ItemKind::LeatherLeggings, ItemKind::LeatherBoots],
            Self::Chain => [ItemKind::ChainmailLeggings, ItemKind::ChainmailBoots],
            Self::Iron => [ItemKind::IronLeggings, ItemKind::IronBoots],
            Self::Diamond => [ItemKind::DiamondLeggings, ItemKind::DiamondBoots],
        }
    }
}

/// The pickaxes by tier, with their efficiency and sharpness.
pub const PICKAXES: [(ItemKind, i16, i16); 4] = [
    (ItemKind::WoodenPickaxe, 1, 0),
    (ItemKind::IronPickaxe, 2, 0),
    (ItemKind::GoldenPickaxe, 3, 2),
    (ItemKind::DiamondPickaxe, 3, 0),
];
pub const AXES: [(ItemKind, i16, i16); 4] = [
    (ItemKind::WoodenAxe, 1, 0),
    (ItemKind::StoneAxe, 1, 0),
    (ItemKind::IronAxe, 2, 0),
    (ItemKind::DiamondAxe, 3, 0),
];

/// A pickaxe or axe of a tier from 1 to 4.
pub fn tool(tiers: &[(ItemKind, i16, i16); 4], tier: u8) -> ItemStack {
    let (kind, efficiency, sharpness) = tiers[usize::from(tier.clamp(1, 4)) - 1];
    let mut stack = bind(ItemStack::new(kind, 1, None));
    enchant(&mut stack, "efficiency", efficiency);
    enchant(&mut stack, "sharpness", sharpness);
    stack
}

pub fn shears() -> ItemStack {
    bind(ItemStack::new(ItemKind::Shears, 1, None))
}

fn dye(color: TeamColor) -> i32 {
    match color {
        TeamColor::Red => 0xB02E26,
        TeamColor::Blue => 0x3C44AA,
        TeamColor::Green => 0x80C71F,
        TeamColor::Yellow => 0xFED83D,
        TeamColor::Aqua => 0x169C9C,
        TeamColor::White => 0xF9FFFE,
        TeamColor::Pink => 0xF38BAA,
        TeamColor::Gray => 0x474F52,
    }
}

/// One piece of worn armor, with the protection that the team has.
fn piece(kind: ItemKind, color: TeamColor, protection: u8) -> ItemStack {
    let mut stack = bind(ItemStack::new(kind, 1, None));
    if kind.to_str().starts_with("leather_") {
        nbt_mut(&mut stack).insert("display", compound!("color" => dye(color)));
    }
    enchant(&mut stack, "protection", protection.into());
    stack
}

/// The gear of a player in a match. Swords are bought items and are lost on
/// death; the rest stays, and tools lose a tier.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Gear {
    /// The match this belongs to. Another match starts from nothing.
    game: Option<MatchId>,
    pub armor: Armor,
    /// 0 without one, then 1 to 4.
    pub pickaxe: u8,
    pub axe: u8,
    pub shears: bool,
    /// The wooden sword has been handed out for this life.
    dressed: bool,
}

impl Gear {
    /// Wears and owns what `other` does, for a lesson.
    #[cfg(any(test, feature = "testing"))]
    pub fn replace(&mut self, other: Self) {
        (self.armor, self.pickaxe) = (other.armor, other.pickaxe);
        (self.axe, self.shears) = (other.axe, other.shears);
    }

    /// The gear of someone who comes back after a disconnection, which costs
    /// what a death does.
    pub fn after_absence(mut self) -> Self {
        self.pickaxe = lower(self.pickaxe);
        self.axe = lower(self.axe);
        self.dressed = false;
        self
    }
}

/// Puts an inventory in order: the armor, the tools that are owned and a sword,
/// each once, with the team's enchantments.
pub fn outfit(
    inventory: &mut Inventory,
    cursor: &mut ItemStack,
    gear: &Gear,
    upgrades: &Upgrades,
    color: TeamColor,
) -> bool {
    let mut changed = false;
    let [leggings, boots] = gear.armor.leggings_and_boots();
    let worn = [
        ItemKind::LeatherHelmet,
        ItemKind::LeatherChestplate,
        leggings,
        boots,
    ];
    for (slot, kind) in ARMOR_SLOTS.zip(worn) {
        changed |= put(inventory, slot, piece(kind, color, upgrades.protection));
    }

    let sharpness = i16::from(upgrades.sharpness);
    let loose = |slot: &u16| !ARMOR_SLOTS.contains(slot);
    let slots = || (0..inventory_len()).filter(loose);
    for slot in slots() {
        let mut stack = inventory.slot(slot).clone();
        if is_sword(stack.item) && !stack.is_empty() {
            enchant(&mut stack, "sharpness", sharpness);
            changed |= put(inventory, slot, stack);
        }
    }
    if is_sword(cursor.item) && !cursor.is_empty() {
        enchant(cursor, "sharpness", sharpness);
    }

    // The bound items that belong outside the armor slots.
    // The wooden sword is there only while there is no other.
    let mut wanted = Vec::new();
    let bought = slots()
        .map(|slot| inventory.slot(slot))
        .chain([&*cursor])
        .any(|stack| !stack.is_empty() && is_sword(stack.item) && !bound(stack));
    if !bought {
        let mut sword = bind(ItemStack::new(ItemKind::WoodenSword, 1, None));
        enchant(&mut sword, "sharpness", sharpness);
        wanted.push(sword);
    }
    if gear.pickaxe > 0 {
        wanted.push(tool(&PICKAXES, gear.pickaxe));
    }
    if gear.axe > 0 {
        let mut axe = tool(&AXES, gear.axe);
        enchant(&mut axe, "sharpness", sharpness);
        wanted.push(axe);
    }
    if gear.shears {
        wanted.push(shears());
    }
    let family = |stack: &ItemStack| {
        let name = stack.item.to_str();
        name.rsplit('_').next().unwrap_or(name)
    };
    let mut found = vec![false; wanted.len()];
    let mut check = |stack: &ItemStack| -> Option<ItemStack> {
        if !bound(stack) {
            return None;
        }
        let index = wanted.iter().position(|w| family(w) == family(stack));
        match index {
            Some(index) if !found[index] => {
                found[index] = true;
                (*stack != wanted[index]).then(|| wanted[index].clone())
            }
            _ => Some(ItemStack::EMPTY),
        }
    };
    for slot in slots() {
        if let Some(stack) = check(inventory.slot(slot)) {
            changed |= put(inventory, slot, stack);
        }
    }
    if let Some(stack) = check(cursor) {
        *cursor = stack;
        changed = true;
    }
    for (stack, _) in wanted.into_iter().zip(found).filter(|(_, found)| !found) {
        let first = is_sword(stack.item).then_some(TOOL_SLOT);
        let free = first
            .into_iter()
            .chain(storage())
            .find(|&slot| inventory.slot(slot).is_empty());
        if let Some(slot) = free {
            changed |= put(inventory, slot, stack);
        }
    }
    changed
}

fn inventory_len() -> u16 {
    OFF_HAND + 1
}

fn put(inventory: &mut Inventory, slot: u16, stack: ItemStack) -> bool {
    let changed = *inventory.slot(slot) != stack;
    if changed {
        inventory.set_slot(slot, stack);
    }
    changed
}

/// Sends a client its inventory again. A client that moved something believes
/// its own result, so changed slots alone are not enough.
pub fn resend(inventory: &mut Inventory, window: bool) {
    // With a window open only the main slots and the hotbar can be sent.
    inventory.changed |= if window {
        ((1 << OFF_HAND) - 1) & !((1 << MAIN) - 1)
    } else {
        u64::MAX
    };
}

pub fn clear(entry: &mut PlayerQueryItem) {
    for slot in 0..entry.inventory.slot_count() {
        entry.inventory.set_slot(slot, ItemStack::EMPTY);
    }
    entry.inventory.changed = u64::MAX; // Send all slots, whatever the client has.
    entry.cursor.0 = ItemStack::EMPTY;
}

/// The items that every life starts with. `outfit` adds the team's gear.
pub fn starting_kit(entry: &mut PlayerQueryItem) {
    let sword = bind(ItemStack::new(ItemKind::WoodenSword, 1, None));
    entry.inventory.set_slot(TOOL_SLOT, sword);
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
        if stack.item != kind || stack.is_empty() {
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

/// How many more items of a stack's kind fit on a slot.
fn fits(slot: &ItemStack, stack: &ItemStack) -> i8 {
    if slot.is_empty() {
        stack.item.max_stack()
    } else if slot.item == stack.item && slot.nbt == stack.nbt {
        (stack.item.max_stack() - slot.count).max(0)
    } else {
        0
    }
}

/// Adds a stack to stacks like it first, then to free slots other than `keep`.
/// Returns how many did not fit.
pub fn store_around(inventory: &mut Inventory, stack: &ItemStack, keep: Option<u16>) -> i8 {
    let mut count = stack.count.max(0);
    for free in [false, true] {
        for slot in storage().filter(|slot| Some(*slot) != keep) {
            let held = inventory.slot(slot);
            let amount = fits(held, stack).min(count);
            if amount > 0 && held.is_empty() == free {
                let total = held.count.max(0) + amount;
                inventory.set_slot(slot, stack.clone().with_count(total));
                count -= amount;
            }
        }
    }
    count
}

/// Adds a stack to the inventory. Returns how many did not fit.
pub fn store_stack(inventory: &mut Inventory, stack: &ItemStack) -> i8 {
    store_around(inventory, stack, None)
}

/// Adds plain items to the inventory. Returns how many did not fit.
pub fn store(inventory: &mut Inventory, kind: ItemKind, count: i8) -> i8 {
    store_stack(inventory, &ItemStack::new(kind, count, None))
}

/// Undoes whatever a player did with the offhand. The shield stays there during
/// a life, because clients since 1.9 block with it, and nothing goes there at
/// other times. What was put there goes back to where the shield is now, or into
/// the hand. Returns whether anything moved.
fn lock_offhand(
    inventory: &mut Inventory,
    cursor: &mut ItemStack,
    hand: u16,
    living: bool,
) -> bool {
    let there = inventory.slot(OFF_HAND).clone();
    if !living {
        if there.is_empty() {
            return false;
        }
        inventory.set_slot(OFF_HAND, ItemStack::EMPTY);
        if inventory.slot(hand).is_empty() {
            inventory.set_slot(hand, there);
        } else {
            store_stack(inventory, &there);
        }
        return true;
    }
    if there.item == ItemKind::Shield && !there.is_empty() {
        return false;
    }
    let shield = |stack: &ItemStack| stack.item == ItemKind::Shield && !stack.is_empty();
    if let Some(slot) = (0..OFF_HAND).find(|&slot| shield(inventory.slot(slot))) {
        inventory.set_slot(slot, there);
    } else if shield(cursor) {
        *cursor = there;
    } else if store_stack(&mut inventory.clone(), &there) == 0 {
        store_stack(inventory, &there);
    } else {
        return false; // No room to put it, so it is better left than lost.
    }
    inventory.set_slot(OFF_HAND, ItemStack::new(ItemKind::Shield, 1, None));
    true
}

/// Keeps `Gear` in step with the match, and tools lose a tier at death.
fn track(
    mut commands: Commands,
    mut died: EventReader<PlayerDied>,
    mut respawned: EventReader<PlayerRespawned>,
    mut players: Query<(Entity, &Player, Option<&mut Gear>), Without<Despawned>>,
) {
    let died: Vec<_> = died.read().map(|death| death.victim).collect();
    let respawned: Vec<_> = respawned.read().map(|event| event.player).collect();
    for (entity, player, gear) in &mut players {
        let Some(mut gear) = gear else {
            commands.entity(entity).insert(Gear::default());
            continue;
        };
        if gear.game != player.match_id {
            *gear = Gear {
                game: player.match_id,
                ..Gear::default()
            };
        }
        if died.contains(&entity) {
            gear.pickaxe = lower(gear.pickaxe);
            gear.axe = lower(gear.axe);
        }
        if died.contains(&entity) || respawned.contains(&entity) || player.life != Life::Alive {
            gear.dressed = false;
        }
    }
}

/// One tier less, but never below the first.
fn lower(tier: u8) -> u8 {
    tier.saturating_sub(1).max(tier.min(1))
}

type Dressed = (
    &'static Player,
    &'static mut Gear,
    &'static mut Inventory,
    &'static mut CursorItem,
    &'static mut valence::inventory::HeldItem,
    Option<&'static valence::inventory::OpenInventory>,
    &'static mut Client,
    &'static valence::inventory::ClientInventoryState,
);

/// Dresses players who are alive and keeps their gear where it belongs.
fn maintain(
    matches: Query<&Match, Without<Despawned>>,
    mut players: Query<Dressed, Without<Despawned>>,
) {
    for (player, mut gear, mut inventory, mut cursor, mut held, open, mut client, state) in
        &mut players
    {
        let mut stack = cursor.0.clone();
        // Only a real change should look like one to other systems.
        let quiet = inventory.bypass_change_detection();
        let living = player.life == Life::Alive;
        let mut changed = lock_offhand(quiet, &mut stack, held.slot(), living);
        let seat = player.alive();
        let game = seat.and_then(|seat| Some((seat, matches.get(seat.id).ok()?)));
        let game = game.filter(|(_, game)| game.playing());
        if let Some((seat, game)) = game {
            let upgrades = &game.teams[seat.team].upgrades;
            let color = game.base(seat.team).color;
            changed |= outfit(quiet, &mut stack, &gear, upgrades, color);
        } else if !changed {
            continue;
        }
        if changed || !gear.dressed {
            inventory.set_changed();
        }
        if stack != cursor.0 {
            cursor.0 = stack;
        }
        if game.is_some() && !gear.dressed {
            gear.dressed = true;
            held.set_slot(TOOL_SLOT);
            inventory.changed = u64::MAX;
        } else if changed {
            resend(&mut inventory, open.is_some());
            if open.is_some() {
                // The open window has no armor slots, so Valence leaves them
                // out. Clients take their own window whole at any time.
                client.write_packet(&InventoryS2c {
                    window_id: 0,
                    state_id: VarInt(state.state_id().0),
                    slots: Cow::Owned(inventory.slots().cloned().collect()),
                    carried_item: Cow::Borrowed(&cursor.0),
                });
            }
        }
    }
}

/// The pieces of gear that stay with a player.
pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (track, maintain).chain().in_set(GameSet::Present));
}
