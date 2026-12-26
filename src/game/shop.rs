//! The item shop: its products, its menu and buying.
//!
//! Every player gets a menu entity of their own, so that prices show what that
//! player can afford. It lives as long as the player has it open.

use valence::inventory::{ClickSlotEvent, InventoryKind, OpenInventory};
use valence::nbt::{compound, Compound, List};
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::ClickMode;

use super::commands::{self, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply};
use super::items::{self, Armor, Gear};
use super::matches::{Match, MatchScoped};
use super::player::{Player, PlayerQuery, PlayerQueryItem, Seat};
use super::signals::{PurchaseRefused, Purchased, Refusal};
use super::stats::Profile;
use super::upgrades::{self, UPGRADES};
use super::utility::{self, Tracking};
use super::{combat, GameSet};
use crate::arena::{self, TeamColor};
use crate::config::{Currency, Gameplay, Price};

mod free;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Category {
    #[default]
    QuickBuy,
    Blocks,
    Melee,
    Armour,
    Tools,
    Ranged,
    Potions,
    Utility,
    /// Only in the menu of free items.
    Resources,
}

/// The categories in the order of the top row, with their names and icons.
const CATEGORIES: [(Category, &str, ItemKind); 8] = [
    (Category::QuickBuy, "Quick Buy", ItemKind::NetherStar),
    (Category::Blocks, "Blocks", ItemKind::Terracotta),
    (Category::Melee, "Melee", ItemKind::GoldenSword),
    (Category::Armour, "Armour", ItemKind::ChainmailBoots),
    (Category::Tools, "Tools", ItemKind::StonePickaxe),
    (Category::Ranged, "Ranged", ItemKind::Bow),
    (Category::Potions, "Potions", ItemKind::BrewingStand),
    (Category::Utility, "Utility", ItemKind::Tnt),
];

/// What a product gives.
#[derive(Clone, Copy, Debug)]
pub enum Goods {
    /// Plain items, which stack with any of their kind.
    Items(ItemKind, i8),
    /// Sixteen wool or four glass in the team's color.
    Wool(i8),
    Glass(i8),
    /// An item with a name of its own, and perhaps a tag and enchantments.
    Special {
        item: ItemKind,
        count: i8,
        tag: Option<&'static str>,
        enchantments: &'static [(&'static str, i16)],
    },
    /// A drink: the effect's number, its level and how long it lasts.
    Potion {
        tag: &'static str,
        effect: i32,
        level: u8,
        seconds: i32,
        color: i32,
    },
    Armor(Armor),
    Shears,
    /// The next tier of each.
    Pickaxe,
    Axe,
}

pub struct Product {
    /// The name for `/buy` and for its price in `gameplay.toml`.
    pub id: &'static str,
    pub name: &'static str,
    pub category: Category,
    pub goods: Goods,
}

const fn product(
    id: &'static str,
    name: &'static str,
    category: Category,
    goods: Goods,
) -> Product {
    Product {
        id,
        name,
        category,
        goods,
    }
}

const fn special(
    item: ItemKind,
    count: i8,
    tag: Option<&'static str>,
    enchantments: &'static [(&'static str, i16)],
) -> Goods {
    Goods::Special {
        item,
        count,
        tag,
        enchantments,
    }
}

const fn potion(tag: &'static str, effect: i32, level: u8, seconds: i32, color: i32) -> Goods {
    Goods::Potion {
        tag,
        effect,
        level,
        seconds,
        color,
    }
}

use Category as C;
use Goods::{Items, Wool};

/// Everything the item shop sells.
pub const PRODUCTS: [Product; 36] = [
    product("wool", "16 Team Wool", C::Blocks, Wool(16)),
    product(
        "clay",
        "16 Hardened Clay",
        C::Blocks,
        Items(ItemKind::Terracotta, 16),
    ),
    product("glass", "4 Blast-Proof Glass", C::Blocks, Goods::Glass(4)),
    product(
        "end_stone",
        "12 End Stone",
        C::Blocks,
        Items(ItemKind::EndStone, 12),
    ),
    product("ladder", "8 Ladders", C::Blocks, Items(ItemKind::Ladder, 8)),
    product(
        "wood",
        "16 Oak Planks",
        C::Blocks,
        Items(ItemKind::OakPlanks, 16),
    ),
    product(
        "obsidian",
        "4 Obsidian",
        C::Blocks,
        Items(ItemKind::Obsidian, 4),
    ),
    product(
        "stone_sword",
        "Stone Sword",
        C::Melee,
        Items(ItemKind::StoneSword, 1),
    ),
    product(
        "iron_sword",
        "Iron Sword",
        C::Melee,
        Items(ItemKind::IronSword, 1),
    ),
    product(
        "diamond_sword",
        "Diamond Sword",
        C::Melee,
        Items(ItemKind::DiamondSword, 1),
    ),
    product(
        "stick",
        "Knockback Stick",
        C::Melee,
        special(ItemKind::Stick, 1, None, &[("knockback", 1)]),
    ),
    product(
        "chain_armor",
        "Chainmail Armor",
        C::Armour,
        Goods::Armor(Armor::Chain),
    ),
    product(
        "iron_armor",
        "Iron Armor",
        C::Armour,
        Goods::Armor(Armor::Iron),
    ),
    product(
        "diamond_armor",
        "Diamond Armor",
        C::Armour,
        Goods::Armor(Armor::Diamond),
    ),
    product("shears", "Shears", C::Tools, Goods::Shears),
    product("pickaxe", "Pickaxe", C::Tools, Goods::Pickaxe),
    product("axe", "Axe", C::Tools, Goods::Axe),
    product("arrows", "8 Arrows", C::Ranged, Items(ItemKind::Arrow, 8)),
    product(
        "bow",
        "Bow",
        C::Ranged,
        special(ItemKind::Bow, 1, None, &[]),
    ),
    product(
        "power_bow",
        "Power Bow",
        C::Ranged,
        special(ItemKind::Bow, 1, None, &[("power", 1)]),
    ),
    product(
        "punch_bow",
        "Punch Bow",
        C::Ranged,
        special(ItemKind::Bow, 1, None, &[("power", 1), ("punch", 1)]),
    ),
    product(
        "speed",
        "Speed II Potion (45s)",
        C::Potions,
        potion("speed", 1, 2, 45, 0x7CAFC6),
    ),
    product(
        "jump",
        "Jump V Potion (45s)",
        C::Potions,
        potion("jump", 8, 5, 45, 0x22FF4C),
    ),
    product(
        "invisibility",
        "Invisibility Potion (30s)",
        C::Potions,
        potion("invisibility", 14, 1, 30, 0x7F8392),
    ),
    product(
        "golden_apple",
        "Golden Apple",
        C::Utility,
        Items(ItemKind::GoldenApple, 1),
    ),
    product(
        "bedbug",
        "Bed Bug",
        C::Utility,
        special(ItemKind::Snowball, 1, None, &[]),
    ),
    product(
        "dream_defender",
        "Dream Defender",
        C::Utility,
        special(ItemKind::IronGolemSpawnEgg, 1, None, &[]),
    ),
    product(
        "fireball",
        "Fireball",
        C::Utility,
        Items(ItemKind::FireCharge, 1),
    ),
    product("tnt", "TNT", C::Utility, Items(ItemKind::Tnt, 1)),
    product(
        "ender_pearl",
        "Ender Pearl",
        C::Utility,
        Items(ItemKind::EnderPearl, 1),
    ),
    product(
        "water_bucket",
        "Water Bucket",
        C::Utility,
        Items(ItemKind::WaterBucket, 1),
    ),
    product(
        "bridge_egg",
        "Bridge Egg",
        C::Utility,
        special(ItemKind::Egg, 1, None, &[]),
    ),
    product(
        "magic_milk",
        "Magic Milk",
        C::Utility,
        special(ItemKind::MilkBucket, 1, None, &[]),
    ),
    product(
        "sponge",
        "4 Sponges",
        C::Utility,
        Items(ItemKind::Sponge, 4),
    ),
    product(
        "popup_tower",
        "Compact Pop-up Tower",
        C::Utility,
        special(ItemKind::Chest, 1, Some("tower"), &[]),
    ),
    product(
        "compass",
        "Player Tracker",
        C::Utility,
        special(ItemKind::Compass, 1, Some("compass"), &[]),
    ),
];

/// The price names of the tiers of the tools.
const PICKAXE_PRICES: [&str; 4] = [
    "pickaxe",
    "iron_pickaxe",
    "golden_pickaxe",
    "diamond_pickaxe",
];
const AXE_PRICES: [&str; 4] = ["axe", "stone_axe", "iron_axe", "diamond_axe"];

/// The Quick Buy page of a player who has not made one of their own.
const DEFAULT_QUICK_BUY: [&str; 21] = [
    "wool",
    "stone_sword",
    "chain_armor",
    "pickaxe",
    "bow",
    "speed",
    "tnt",
    "wood",
    "iron_sword",
    "iron_armor",
    "shears",
    "arrows",
    "golden_apple",
    "fireball",
    "end_stone",
    "diamond_sword",
    "diamond_armor",
    "axe",
    "ender_pearl",
    "water_bucket",
    "popup_tower",
];

/// Where the products of a page are shown: three rows of seven.
pub const ITEM_SLOTS: [u16; 21] = [
    19, 20, 21, 22, 23, 24, 25, 28, 29, 30, 31, 32, 33, 34, 37, 38, 39, 40, 41, 42, 43,
];

pub fn find(id: &str) -> Option<&'static Product> {
    PRODUCTS.iter().find(|product| product.id == id)
}

/// The price name of what a player would get, which for tools is the next tier.
/// `None` when they have it already.
fn price_name(product: &Product, gear: &Gear) -> Option<&'static str> {
    match product.goods {
        Goods::Armor(armor) => (gear.armor < armor).then_some(product.id),
        Goods::Shears => (!gear.shears).then_some(product.id),
        Goods::Pickaxe => PICKAXE_PRICES.get(usize::from(gear.pickaxe)).copied(),
        Goods::Axe => AXE_PRICES.get(usize::from(gear.axe)).copied(),
        _ => Some(product.id),
    }
}

/// The items that a product gives, or that stand for it in the menu.
fn stack(product: &Product, gear: &Gear, color: TeamColor) -> ItemStack {
    let named = |mut stack: ItemStack| {
        items::label(&mut stack, items::json(product.name, "white"), Vec::new());
        stack
    };
    match product.goods {
        Items(kind, count) => ItemStack::new(kind, count, None),
        Wool(count) => ItemStack::new(color.wool().0, count, None),
        Goods::Glass(count) => ItemStack::new(items::glass(color).0, count, None),
        Goods::Special {
            item,
            count,
            tag,
            enchantments,
        } => {
            let mut stack = match tag {
                Some(tag) => items::tagged(item, count, tag),
                None => ItemStack::new(item, count, None),
            };
            for &(name, level) in enchantments {
                items::enchant(&mut stack, name, level);
            }
            named(stack)
        }
        Goods::Potion {
            tag,
            effect,
            level,
            seconds,
            color,
        } => {
            let mut stack = items::tagged(ItemKind::Potion, 1, tag);
            let mut entry = Compound::new();
            entry.insert("Id", effect);
            entry.insert("Amplifier", (level - 1) as i8);
            entry.insert("Duration", seconds * 20);
            let nbt = stack.nbt.get_or_insert_with(Compound::new);
            nbt.insert("CustomPotionEffects", List::Compound(vec![entry]));
            nbt.insert("CustomPotionColor", color);
            named(stack)
        }
        Goods::Armor(armor) => ItemStack::new(armor.leggings_and_boots()[1], 1, None),
        Goods::Shears => items::shears(),
        Goods::Pickaxe => items::tool(&items::PICKAXES, gear.pickaxe + 1),
        Goods::Axe => items::tool(&items::AXES, gear.axe + 1),
    }
}

/// A price in words, such as "4 iron".
pub fn cost(price: Price) -> String {
    format!("{} {}", price.amount, currency_name(price.currency))
}

fn currency_name(currency: Currency) -> &'static str {
    match currency {
        Currency::Iron => "iron",
        Currency::Gold => "gold",
        Currency::Diamond => "diamonds",
        Currency::Emerald => "emeralds",
    }
}

fn currency_color(currency: Currency) -> &'static str {
    match currency {
        Currency::Iron => "white",
        Currency::Gold => "gold",
        Currency::Diamond => "aqua",
        Currency::Emerald => "dark_green",
    }
}

/// How many more of a currency a player needs for a price.
pub fn missing(inventory: &Inventory, price: Price) -> u16 {
    let held = items::balance(inventory, items::currency(price.currency));
    u16::from(price.amount.max(0) as u8).saturating_sub(held)
}

/// An item of a menu: what it is called and what is said below, with a price
/// that turns red while the player cannot pay it.
pub fn offer(
    icon: ItemStack,
    name: &str,
    price: Option<(Price, u16)>,
    lines: &[&str],
) -> ItemStack {
    let mut stack = icon;
    let mut lore = Vec::new();
    let color = match price {
        Some((price, short)) => {
            let text = format!("Cost: {}", cost(price));
            lore.push(items::json(&text, currency_color(price.currency)));
            if short == 0 {
                lore.push(items::json("You can afford this.", "green"));
                "green"
            } else {
                let text = format!("You need {short} more {}.", currency_name(price.currency));
                lore.push(items::json(&text, "red"));
                "red"
            }
        }
        None => "gray",
    };
    lore.extend(lines.iter().map(|line| items::json(line, "gray")));
    describe(&mut stack, name, color, lore);
    stack
}

fn describe(stack: &mut ItemStack, name: &str, color: &str, lore: Vec<String>) {
    items::label(stack, items::json(name, color), lore);
    // Menu icons show no numbers of their own.
    let nbt = stack.nbt.get_or_insert_with(Compound::new);
    nbt.insert("HideFlags", 2 | 4 | 32i32);
}

/// A plain menu item with a name.
pub fn button(kind: ItemKind, name: &str, color: &str) -> ItemStack {
    let name = items::json(name, color);
    let display = compound!("Name" => name);
    let nbt = compound!("display" => display, "HideFlags" => 2 | 4 | 32i32);
    ItemStack::new(kind, 1, Some(nbt))
}

/// The products of a page, one for each of `ITEM_SLOTS`.
fn page(category: Category, quick: &[Option<String>]) -> Vec<Option<&'static Product>> {
    let mut page: Vec<_> = if category != Category::QuickBuy {
        let listed = PRODUCTS.iter().filter(|p| p.category == category);
        listed.map(Some).collect()
    } else if quick.is_empty() {
        DEFAULT_QUICK_BUY.iter().map(|id| find(id)).collect()
    } else {
        let ids = quick.iter().map(Option::as_deref);
        ids.map(|id| id.and_then(find)).collect()
    };
    page.resize_with(ITEM_SLOTS.len(), || None);
    page
}

/// An empty shop window with its row of categories.
fn tabs(categories: &[(Category, &str, ItemKind)], category: Category) -> Vec<ItemStack> {
    let mut slots = vec![ItemStack::EMPTY; 54];
    for (column, &(shown, name, icon)) in categories.iter().enumerate() {
        let selected = shown == category;
        slots[column] = button(icon, name, if selected { "green" } else { "white" });
        let pane = if selected {
            ItemKind::LimeStainedGlassPane
        } else {
            ItemKind::GrayStainedGlassPane
        };
        slots[9 + column] = button(pane, name, "gray");
    }
    slots[17] = button(ItemKind::GrayStainedGlassPane, "Categories", "gray");
    slots
}

/// The whole item shop as one player sees it.
fn item_menu(
    category: Category,
    gameplay: &Gameplay,
    team_size: usize,
    inventory: &Inventory,
    gear: &Gear,
    color: TeamColor,
    quick: &[Option<String>],
) -> Vec<ItemStack> {
    let mut slots = tabs(&CATEGORIES, category);
    let hint = if category == Category::QuickBuy {
        "Shift click: remove from Quick Buy."
    } else {
        "Shift click: add to or remove from Quick Buy."
    };
    for (product, &slot) in page(category, quick).into_iter().zip(&ITEM_SLOTS) {
        let Some(product) = product else {
            continue;
        };
        let name = price_name(product, gear);
        let price = name.and_then(|name| gameplay.cost(name, team_size));
        let price = price.map(|price| (price, missing(inventory, price)));
        let owned = if price.is_some() {
            "Number key: buy into that slot."
        } else {
            "You have this."
        };
        let icon = stack(product, gear, color);
        slots[usize::from(slot)] = offer(icon, product.name, price, &[owned, hint]);
    }
    slots
}

/// What an inventory and gear become by buying a product, or why not. Nothing
/// is changed here, so a refused purchase takes and gives nothing.
pub fn purchase(
    product: &Product,
    price: impl Fn(&str) -> Option<Price>,
    inventory: &Inventory,
    mut gear: Gear,
    color: TeamColor,
    hotbar: Option<u16>,
) -> Result<(Inventory, Gear), Refusal> {
    let Some(name) = price_name(product, &gear) else {
        return Err(Refusal::AlreadyOwned);
    };
    let price = price(name).ok_or(Refusal::Unknown)?;
    if missing(inventory, price) > 0 {
        return Err(Refusal::CannotAfford(cost(price)));
    }
    let mut after = inventory.clone();
    items::spend(&mut after, items::currency(price.currency), price.amount);
    let placed = match product.goods {
        Goods::Armor(armor) => {
            gear.armor = armor;
            true
        }
        Goods::Shears => {
            gear.shears = true;
            place_tool(&mut after, items::shears(), hotbar)
        }
        Goods::Pickaxe => {
            gear.pickaxe += 1;
            let tool = items::tool(&items::PICKAXES, gear.pickaxe);
            place_tool(&mut after, tool, hotbar)
        }
        Goods::Axe => {
            gear.axe += 1;
            place_tool(&mut after, items::tool(&items::AXES, gear.axe), hotbar)
        }
        _ => {
            let new = stack(product, &gear, color);
            if items::is_sword(new.item) {
                place_sword(&mut after, new, hotbar)
            } else {
                place(&mut after, &new, hotbar)
            }
        }
    };
    if placed {
        Ok((after, gear))
    } else {
        Err(Refusal::NoRoom)
    }
}

/// Puts new items into the inventory, into a chosen hotbar slot if there is one.
/// What was there moves out of the way. False if anything has no room.
fn place(inventory: &mut Inventory, new: &ItemStack, hotbar: Option<u16>) -> bool {
    let Some(slot) = hotbar else {
        return items::store_stack(inventory, new) == 0;
    };
    let held = inventory.slot(slot).clone();
    let max = new.item.max_stack();
    let same = !held.is_empty() && held.item == new.item && held.nbt == new.nbt;
    let already = if same { held.count } else { 0 };
    if !held.is_empty() && !same {
        inventory.set_slot(slot, ItemStack::EMPTY);
        if items::store_around(inventory, &held, Some(slot)) > 0 {
            return false;
        }
    }
    let here = (max - already).clamp(0, new.count);
    if here > 0 {
        inventory.set_slot(slot, new.clone().with_count(already + here));
    }
    let left = new.clone().with_count(new.count - here);
    left.count <= 0 || items::store_around(inventory, &left, Some(slot)) == 0
}

/// A sword takes the place of a worse one.
fn place_sword(inventory: &mut Inventory, new: ItemStack, hotbar: Option<u16>) -> bool {
    let rank = |kind: ItemKind| match kind {
        ItemKind::WoodenSword => 0,
        ItemKind::StoneSword => 1,
        ItemKind::IronSword => 2,
        _ => 3,
    };
    let worse = items::storage().find(|&slot| {
        let held = inventory.slot(slot);
        !held.is_empty() && items::is_sword(held.item) && rank(held.item) < rank(new.item)
    });
    if let Some(slot) = worse {
        inventory.set_slot(slot, ItemStack::EMPTY);
        if hotbar.is_none() {
            inventory.set_slot(slot, new);
            return true;
        }
    }
    place(inventory, &new, hotbar)
}

/// A better tool takes the place of the one it improves.
fn place_tool(inventory: &mut Inventory, new: ItemStack, hotbar: Option<u16>) -> bool {
    let family = |kind: ItemKind| kind.to_str().rsplit('_').next();
    let old = (1..=items::OFF_HAND).find(|&slot| {
        let held = inventory.slot(slot);
        items::bound(held) && family(held.item) == family(new.item)
    });
    match (old, hotbar) {
        (Some(old), Some(slot)) => {
            let other = inventory.replace_slot(slot, new);
            if old != slot {
                inventory.set_slot(old, other);
            }
            true
        }
        (Some(old), None) => {
            inventory.set_slot(old, new);
            true
        }
        (None, hotbar) => place(inventory, &new, hotbar),
    }
}

/// Which menu an entity is, and whose.
#[derive(Component)]
pub struct Menu {
    pub player: Entity,
    pub page: Page,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Items(Category),
    Upgrades,
    /// Every item, for ops, who pay nothing.
    Free(Category),
    /// The teams that a player tracker can point at.
    Tracker,
}

/// Gives a player a window, closing the one they have open.
pub fn open(commands: &mut Commands, entity: Entity, entry: &mut PlayerQueryItem, window: Entity) {
    combat::clear_block(entry);
    // A window that replaces another is only sent if the old one is gone.
    commands
        .entity(entity)
        .remove::<OpenInventory>()
        .insert(OpenInventory::new(window));
}

/// Turning commands and clicks into requests.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChoiceSystems;

/// A player wants to buy, by `/buy` name.
#[derive(Event, Clone, Debug)]
pub struct BuyRequest {
    pub player: Entity,
    pub product: String,
    /// The hotbar slot the number key named.
    pub slot: Option<u16>,
}

/// A player asks a keeper, or `/shop`, for a menu.
#[derive(Event, Clone, Copy, Debug)]
pub struct OpenShop {
    pub player: Entity,
    pub upgrades: bool,
}

/// The seat of a player who stands at a keeper of any base. What they buy is
/// for themselves and their own team.
pub fn at_shop(player: &Player, position: DVec3, game: &Match, upgrades: bool) -> Option<Seat> {
    player.alive().filter(|_| {
        let near = |base: &crate::map::Base| {
            position.distance_squared(arena::feet(base.keeper(upgrades))) <= 16.0
        };
        game.playing() && game.map.bases.iter().any(near)
    })
}

/// Turns `/shop` and `/buy` into requests.
fn commands(
    mut invoked: EventReader<CommandInvoked>,
    mut open_shop: EventWriter<OpenShop>,
    mut buys: EventWriter<BuyRequest>,
) {
    for command in invoked.read() {
        let Some(player) = command.sender.player() else {
            continue;
        };
        match (command.name, command.args.as_slice()) {
            ("shop", []) => {
                open_shop.send(OpenShop {
                    player,
                    upgrades: false,
                });
            }
            ("buy", [item]) => {
                let product = if item == "sword" { "stone_sword" } else { item };
                buys.send(BuyRequest {
                    player,
                    product: product.to_owned(),
                    slot: None,
                });
            }
            _ => {}
        }
    }
}

/// The keys that choose something: either button, or a number, which names a
/// hotbar slot. The offhand key does nothing.
fn chosen_slot(event: &ClickSlotEvent) -> Option<Option<u16>> {
    match (event.mode, event.button) {
        (ClickMode::Click | ClickMode::ShiftClick, 0 | 1) => Some(None),
        (ClickMode::Hotbar, key @ 0..=8) => Some(Some(items::TOOL_SLOT + key as u16)),
        _ => None,
    }
}

/// Reads what a player chose in their menu.
fn choices(
    mut commands: Commands,
    mut clicks: EventReader<ClickSlotEvent>,
    open_menus: Query<&OpenInventory, (With<Player>, Without<Despawned>)>,
    mut menus: Query<&mut Menu, Without<Despawned>>,
    mut profiles: Query<&mut Profile>,
    mut buys: EventWriter<BuyRequest>,
    mut replies: EventWriter<Reply>,
) {
    for event in clicks.read() {
        let Ok(open) = open_menus.get(event.client) else {
            continue;
        };
        let Ok(mut menu) = menus.get_mut(open.entity) else {
            continue;
        };
        let Ok(slot) = u16::try_from(event.slot_id) else {
            continue;
        };
        if event.window_id == 0 || menu.player != event.client {
            continue;
        }
        let Some(hotbar) = chosen_slot(event) else {
            continue;
        };
        let mut request = |product: &str| {
            buys.send(BuyRequest {
                player: event.client,
                product: product.to_owned(),
                slot: hotbar,
            });
        };
        let category = match menu.page {
            Page::Upgrades => {
                if let Some(id) = upgrades::chosen(slot) {
                    request(id);
                }
                continue;
            }
            Page::Items(category) => category,
            Page::Free(_) => continue, // Given by `free`.
            Page::Tracker => {
                commands.entity(event.client).insert(Tracking(slot.into()));
                commands.entity(event.client).remove::<OpenInventory>();
                continue;
            }
        };
        if let Some(&(chosen, ..)) = CATEGORIES.get(usize::from(slot)) {
            menu.page = Page::Items(chosen);
            continue;
        }
        let Some(index) = ITEM_SLOTS.iter().position(|&shown| shown == slot) else {
            continue;
        };
        let mut profile = profiles.get_mut(event.client).ok();
        let quick = profile.as_ref().map_or(&[][..], |p| &p.quick_buy);
        let Some(product) = page(category, quick)[index] else {
            continue;
        };
        if event.mode != ClickMode::ShiftClick {
            request(product.id);
        } else if let Some(profile) = profile.as_mut() {
            let at = (category == Category::QuickBuy).then_some(index);
            let text = toggle_quick(&mut profile.quick_buy, product, at);
            replies.send(Reply::to_player(event.client, text));
        }
    }
}

/// Adds a product to the Quick Buy page, or takes it off. `at` is its place when
/// it was chosen on that page.
fn toggle_quick(quick: &mut Vec<Option<String>>, product: &Product, at: Option<usize>) -> String {
    if quick.is_empty() {
        *quick = DEFAULT_QUICK_BUY.map(|id| Some(id.to_owned())).to_vec();
    }
    quick.resize(ITEM_SLOTS.len(), None);
    let listed = at.or_else(|| {
        quick
            .iter()
            .position(|id| id.as_deref() == Some(product.id))
    });
    if let Some(index) = listed {
        quick[index] = None;
        format!("Removed {} from Quick Buy.", product.name)
    } else if let Some(free) = quick.iter_mut().find(|id| id.is_none()) {
        *free = Some(product.id.to_owned());
        format!("Added {} to Quick Buy.", product.name)
    } else {
        "Quick Buy is full. Shift click something there to remove it.".to_owned()
    }
}

fn open_menu(
    mut commands: Commands,
    matches: Query<&Match, Without<Despawned>>,
    mut wanted: EventReader<OpenShop>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut replies: EventWriter<Reply>,
) {
    for request in wanted.read() {
        let Ok(mut entry) = clients.get_mut(request.player) else {
            continue;
        };
        let game = entry.player.match_id.and_then(|id| matches.get(id).ok());
        let seat =
            game.and_then(|game| at_shop(&entry.player, entry.position.0, game, request.upgrades));
        let Some(seat) = seat else {
            if !request.upgrades {
                let text = "Use /shop at an item shop.";
                replies.send(Reply::to_player(request.player, text));
            }
            continue;
        };
        let (kind, title, page) = if request.upgrades {
            (InventoryKind::Generic9x5, "Team Upgrades", Page::Upgrades)
        } else {
            let page = Page::Items(Category::QuickBuy);
            (InventoryKind::Generic9x6, "Item Shop", page)
        };
        let mut inventory = Inventory::with_title(kind, title);
        inventory.readonly = true;
        let menu = Menu {
            player: request.player,
            page,
        };
        let window = commands.spawn((inventory, menu, MatchScoped(seat.id))).id();
        open(&mut commands, request.player, &mut entry, window);
    }
}

type Shopper = (
    &'static Player,
    &'static Inventory,
    Option<&'static Gear>,
    Option<&'static Profile>,
);

/// Keeps what the open menus show up to date.
fn refresh(
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    players: Query<Shopper, Without<Menu>>,
    mut menus: Query<(&Menu, &mut Inventory), Without<Despawned>>,
) {
    for (menu, mut window) in &mut menus {
        let Ok((player, inventory, gear, profile)) = players.get(menu.player) else {
            continue;
        };
        let Some(seat) = player.seat() else {
            continue;
        };
        let Ok(game) = matches.get(seat.id) else {
            continue;
        };
        let team_size = game.mode.team_size();
        let slots = match menu.page {
            Page::Items(category) => item_menu(
                category,
                &gameplay,
                team_size,
                inventory,
                &gear.copied().unwrap_or_default(),
                game.base(seat.team).color,
                profile.map_or(&[][..], |p| &p.quick_buy),
            ),
            Page::Free(category) => {
                let gear = gear.copied().unwrap_or_default();
                free::menu(category, &gear, game.base(seat.team).color)
            }
            Page::Tracker => utility::tracker_menu(game, seat.team),
            Page::Upgrades => {
                let upgrades = &game.teams[seat.team].upgrades;
                upgrades::menu(upgrades, &gameplay, team_size, inventory)
            }
        };
        for (slot, stack) in (0..).zip(slots) {
            if *window.slot(slot) != stack {
                window.set_slot(slot, stack);
            }
        }
    }
}

/// Removes menus that nobody looks at any more.
fn close_menus(
    mut commands: Commands,
    players: Query<&OpenInventory, Without<Despawned>>,
    menus: Query<(Entity, &Menu), Without<Despawned>>,
) {
    for (entity, menu) in &menus {
        if players
            .get(menu.player)
            .map_or(true, |open| open.entity != entity)
        {
            commands.entity(entity).insert(Despawned);
        }
    }
}

/// Changes only the slots that differ, so only those are sent.
fn replace(inventory: &mut Inventory, after: &Inventory) {
    for slot in 0..after.slot_count() {
        if after.slot(slot) != inventory.slot(slot) {
            inventory.set_slot(slot, after.slot(slot).clone());
        }
    }
}

fn buy(
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    mut requests: EventReader<BuyRequest>,
    mut clients: Query<(PlayerQuery, Option<&mut Gear>), Without<Despawned>>,
    mut bought: EventWriter<Purchased>,
    mut refused: EventWriter<PurchaseRefused>,
) {
    for request in requests.read() {
        let id = request.product.as_str();
        if UPGRADES.iter().any(|upgrade| upgrade.id == id) {
            continue; // Sold by `upgrades`.
        }
        let player = request.player;
        let Ok((mut entry, gear)) = clients.get_mut(player) else {
            continue;
        };
        let mut refuse = |refusal| {
            refused.send(PurchaseRefused { player, refusal });
        };
        let Some(product) = find(id) else {
            refuse(Refusal::Unknown);
            continue;
        };
        let game = entry.player.match_id.and_then(|id| matches.get(id).ok());
        let seat = game.and_then(|game| {
            at_shop(&entry.player, entry.position.0, game, false).map(|seat| (game, seat))
        });
        let (Some((game, seat)), Some(mut gear)) = (seat, gear) else {
            refuse(Refusal::TooFar);
            continue;
        };
        let size = game.mode.team_size();
        let result = purchase(
            product,
            |name| gameplay.cost(name, size),
            &entry.inventory,
            *gear,
            game.base(seat.team).color,
            request.slot,
        );
        match result {
            Ok((after, owned)) => {
                replace(&mut entry.inventory, &after);
                *gear = owned;
                bought.send(Purchased {
                    player,
                    product: product.id,
                    name: product.name,
                });
            }
            Err(refusal) => refuse(refusal),
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    free::plugin(app);
    let names = PRODUCTS.iter().map(|product| product.id);
    let names = names
        .chain(UPGRADES.iter().map(|upgrade| upgrade.id))
        .collect();
    app.add_event::<BuyRequest>()
        .add_event::<OpenShop>()
        .add_command(CommandSpec::simple("items", "/items", Permission::Admin))
        .add_command(CommandSpec::simple("shop", "/shop", Permission::Everyone))
        .add_command(CommandSpec {
            name: "buy",
            usage: "/buy <item>",
            permission: Permission::Everyone,
            args: commands::Args::Choices(names),
        })
        .add_systems(Update, close_menus.in_set(GameSet::Input))
        .add_systems(
            Update,
            (commands, choices, open_menu)
                .chain()
                .in_set(ChoiceSystems)
                .in_set(GameSet::Act),
        )
        .add_systems(Update, buy.in_set(GameSet::Act).after(ChoiceSystems))
        .add_systems(Update, refresh.in_set(GameSet::Present));
}

#[cfg(test)]
mod tests;
