//! The item shop: its menu and buying. What it sells is in `config::Shop`.
//!
//! Every player gets a menu entity of their own, so that prices show what that
//! player can afford. It lives as long as the player has it open.

use valence::inventory::{ClickSlotEvent, InventoryKind, OpenInventory};
use valence::nbt::{compound, Compound};
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::ClickMode;

use super::commands::{Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply};
use super::items::{self, Gear};
use super::matches::{Match, MatchScoped};
use super::player::{Player, PlayerQuery, PlayerQueryItem, Seat};
use super::signals::{PurchaseRefused, Purchased, Refusal};
use super::stats::Profile;
use super::upgrades;
use super::utility::{self, Tracking};
use super::{combat, GameSet};
use crate::arena::{self, TeamColor};
use crate::config::{Cost, Currency, Goods, Price, Prices, Product, Say, Shop, Texts, PAGE};

mod free;

/// A page of the item shop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    QuickBuy,
    /// A category, by its place in the shop.
    Category(usize),
    /// Only in the menu of free items.
    Resources,
}

/// The top row: Quick Buy, or what is there in its place, and the categories.
fn top_row(shop: &Shop, first: (Tab, &'static str, ItemKind)) -> Vec<(Tab, String, ItemKind)> {
    let categories = shop.categories.iter().enumerate();
    let categories = categories.map(|(i, c)| (Tab::Category(i), c.name.clone(), c.icon));
    let first = (first.0, first.1.to_owned(), first.2);
    std::iter::once(first).chain(categories).collect()
}

const QUICK_BUY: (Tab, &str, ItemKind) = (Tab::QuickBuy, "Quick Buy", ItemKind::NetherStar);

/// Where the products of a page are shown: three rows of seven.
pub const ITEM_SLOTS: [u16; PAGE] = [
    19, 20, 21, 22, 23, 24, 25, 28, 29, 30, 31, 32, 33, 34, 37, 38, 39, 40, 41, 42, 43,
];

/// The price of what a player would get, which for tools is the next tier.
/// `None` when they have it already.
fn next_cost<'a>(product: &'a Product, gear: &Gear) -> Option<&'a Cost> {
    let tier = match product.goods {
        Goods::Armor(armor) if gear.armor >= armor => return None,
        Goods::Shears if gear.shears => return None,
        Goods::Pickaxe => usize::from(gear.pickaxe),
        Goods::Axe => usize::from(gear.axe),
        _ => 0,
    };
    product.costs.get(tier)
}

/// The items that a product gives, or that stand for it in the menu.
fn stack(product: &Product, gear: &Gear, color: TeamColor) -> ItemStack {
    let mut stack = match product.goods {
        Goods::Items(kind, count) => ItemStack::new(kind, count, None),
        Goods::Wool(count) => ItemStack::new(color.wool().0, count, None),
        Goods::Glass(count) => ItemStack::new(items::glass(color).0, count, None),
        Goods::Tagged(kind, count, tag) => items::tagged(kind, count, tag),
        Goods::Potion {
            count,
            effect,
            level,
            seconds,
            color,
        } => utility::potion(count, (effect, level, seconds), color),
        Goods::Armor(armor) => ItemStack::new(armor.leggings_and_boots()[1], 1, None),
        Goods::Shears => items::shears(),
        Goods::Pickaxe => items::tool(&items::PICKAXES, gear.pickaxe + 1),
        Goods::Axe => items::tool(&items::AXES, gear.axe + 1),
    };
    for (name, level) in &product.enchantments {
        items::enchant(&mut stack, name, *level);
    }
    if product.own_name {
        items::label(&mut stack, items::json(&product.name, "white"), Vec::new());
    }
    stack
}

/// A price in words, such as "4 Iron", in the color of its currency.
pub fn cost(price: Price) -> String {
    let code = match price.currency {
        Currency::Iron => 'f',
        Currency::Gold => '6',
        Currency::Diamond => 'b',
        Currency::Emerald => '2',
    };
    let plural = match price.currency {
        Currency::Diamond | Currency::Emerald if price.amount != 1 => "s",
        _ => "",
    };
    let name = currency_name(price.currency);
    format!("§{code}{} {name}{plural}", price.amount)
}

fn currency_name(currency: Currency) -> &'static str {
    match currency {
        Currency::Iron => "Iron",
        Currency::Gold => "Gold",
        Currency::Diamond => "Diamond",
        Currency::Emerald => "Emerald",
    }
}

/// A currency, as in "not enough Diamonds".
fn currencies(currency: Currency) -> String {
    let plural = match currency {
        Currency::Diamond | Currency::Emerald => "s",
        _ => "",
    };
    format!("{}{plural}", currency_name(currency))
}

/// What keeps a player from paying a price.
fn lacking(price: Price) -> String {
    format!("§cYou don't have enough {}!", currencies(price.currency))
}

/// Why a purchase was refused, with how much is missing.
pub fn unaffordable(price: Price, short: u16) -> Refusal {
    Refusal::CannotAfford(currencies(price.currency), short)
}

/// How many more of a currency a player needs for a price.
pub fn missing(inventory: &Inventory, price: Price) -> u16 {
    let held = items::balance(inventory, items::currency(price.currency));
    u16::from(price.amount.max(0) as u8).saturating_sub(held)
}

/// The letters of a line of a tooltip.
const LINE: usize = 32;

/// A text in lines short enough for a tooltip.
fn wrap(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.len() + word.len() < LINE => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// An item of a menu: what it is and does, more lines, and what a click does.
/// Its name is red while the player cannot pay for it.
pub fn offer(
    icon: ItemStack,
    name: &str,
    price: Option<(Price, u16)>,
    text: &str,
    more: &[String],
) -> ItemStack {
    let end = match price {
        None => "§aUNLOCKED".to_owned(),
        Some((_, 0)) => "§eClick to purchase!".to_owned(),
        Some((price, _)) => lacking(price),
    };
    let mut lines = Vec::new();
    if let Some((price, _)) = price {
        lines.push(format!("§7Cost: {}", cost(price)));
        lines.push(String::new());
    }
    lines.extend(wrap(text));
    lines.push(String::new());
    lines.extend(more.iter().cloned());
    lines.push(end);
    let color = match price {
        Some((_, short)) if short > 0 => "red",
        _ => "green",
    };
    let mut stack = icon;
    describe(&mut stack, name, color, &lines);
    stack
}

pub fn describe(stack: &mut ItemStack, name: &str, color: &str, lines: &[String]) {
    let lore = lines.iter().map(|line| items::json(line, "gray")).collect();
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

/// Leaves a page for the one before it.
pub const BACK_SLOT: u16 = 49;

pub fn back_button() -> ItemStack {
    button(ItemKind::Arrow, "Go Back", "green")
}

/// A place of the Quick Buy page with nothing in it.
fn empty_place(lines: &[&str]) -> ItemStack {
    let mut pane = ItemStack::new(ItemKind::RedStainedGlassPane, 1, None);
    let lines: Vec<_> = lines.iter().map(|&line| line.to_owned()).collect();
    describe(&mut pane, "Empty slot!", "red", &lines);
    pane
}

/// The products of a page, one for each of `ITEM_SLOTS`, by their place in the
/// shop.
fn page(shop: &Shop, tab: Tab, quick: &[Option<String>]) -> Vec<Option<usize>> {
    let mut page: Vec<_> = match tab {
        Tab::QuickBuy if quick.is_empty() => shop.quick_buy.clone(),
        Tab::QuickBuy => {
            let ids = quick.iter().map(Option::as_deref);
            ids.map(|id| id.and_then(|id| shop.find(id))).collect()
        }
        Tab::Category(category) => (0..shop.items.len())
            .filter(|&index| shop.items[index].category == category)
            .map(Some)
            .collect(),
        Tab::Resources => Vec::new(),
    };
    page.resize_with(ITEM_SLOTS.len(), || None);
    page
}

/// The places to click for a product, from the page that the menu opens with:
/// its category, then the product.
#[allow(dead_code)] // For bots.
pub fn way_to(shop: &Shop, id: &str) -> Option<[u16; 2]> {
    let wanted = shop.find(id)?;
    let category = shop.items[wanted].category;
    let page = page(shop, Tab::Category(category), &[]);
    let index = page.iter().position(|&index| index == Some(wanted))?;
    Some([category as u16 + 1, ITEM_SLOTS[index]])
}

/// An empty shop window with its top row.
fn tabs(row: &[(Tab, String, ItemKind)], tab: Tab) -> Vec<ItemStack> {
    let mut slots = vec![ItemStack::EMPTY; 54];
    for (column, (shown, name, icon)) in row.iter().enumerate() {
        let selected = *shown == tab;
        slots[column] = button(*icon, name, if selected { "green" } else { "white" });
        let pane = if selected {
            ItemKind::LimeStainedGlassPane
        } else {
            ItemKind::GrayStainedGlassPane
        };
        slots[9 + column] = button(pane, name, "gray");
    }
    for slot in &mut slots[9 + row.len()..18] {
        *slot = button(ItemKind::GrayStainedGlassPane, "Categories", "gray");
    }
    slots
}

/// Who looks at the shop, as far as it matters for what they see.
struct Look<'a> {
    shop: &'a Shop,
    prices: Prices,
    inventory: &'a Inventory,
    gear: Gear,
    color: TeamColor,
    quick: &'a [Option<String>],
}

impl Look<'_> {
    /// The whole item shop.
    fn items(&self, tab: Tab) -> Vec<ItemStack> {
        let mut slots = tabs(&top_row(self.shop, QUICK_BUY), tab);
        let own = tab == Tab::QuickBuy;
        let hint = if own {
            "§bSneak Click to remove from Quick Buy!"
        } else {
            "§bSneak Click to add to Quick Buy"
        };
        let page = page(self.shop, tab, self.quick);
        for (product, &slot) in page.into_iter().zip(&ITEM_SLOTS) {
            let shown = &mut slots[usize::from(slot)];
            let Some(product) = product else {
                if own {
                    *shown = empty_place(&[
                        "§7This is a Quick Buy slot!",
                        "§bSneak Click §7any item in the",
                        "§7shop to put it here.",
                    ]);
                }
                continue;
            };
            let product = &self.shop.items[product];
            let price = next_cost(product, &self.gear).map(|cost| cost.at(self.prices));
            let price = price.map(|price| (price, missing(self.inventory, price)));
            let icon = stack(product, &self.gear, self.color);
            let more = [hint.to_owned()];
            *shown = offer(icon, &product.name, price, &product.text, &more);
        }
        slots
    }

    /// The Quick Buy page, to choose where a product goes.
    fn place(&self, product: usize) -> Vec<ItemStack> {
        let mut slots = vec![ItemStack::EMPTY; 54];
        slots[usize::from(BACK_SLOT)] = back_button();
        if let Some(product) = self.shop.items.get(product) {
            let mut icon = stack(product, &self.gear, self.color);
            let lines = ["§7Adding this to Quick Buy."].map(str::to_owned);
            describe(&mut icon, &product.name, "green", &lines);
            slots[4] = icon;
        }
        let places = page(self.shop, Tab::QuickBuy, self.quick);
        for (product, &slot) in places.into_iter().zip(&ITEM_SLOTS) {
            slots[usize::from(slot)] = match product {
                Some(product) => {
                    let product = &self.shop.items[product];
                    let mut icon = stack(product, &self.gear, self.color);
                    let lines = ["§eClick to replace!".to_owned()];
                    describe(&mut icon, &product.name, "green", &lines);
                    icon
                }
                None => empty_place(&["§eClick to set!"]),
            };
        }
        slots
    }
}

/// What an inventory and gear become by buying a product, or why not. Nothing
/// is changed here, so a refused purchase takes and gives nothing.
pub fn purchase(
    product: &Product,
    price: impl Fn(&Cost) -> Price,
    inventory: &Inventory,
    mut gear: Gear,
    color: TeamColor,
    hotbar: Option<u16>,
) -> Result<(Inventory, Gear), Refusal> {
    let Some(cost) = next_cost(product, &gear) else {
        return Err(Refusal::AlreadyOwned);
    };
    let price = price(cost);
    let short = missing(inventory, price);
    if short > 0 {
        return Err(unaffordable(price, short));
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
    Items(Tab),
    /// Where on the Quick Buy page a product goes, by its place in the shop.
    Place(usize),
    Upgrades,
    /// Every item, for ops, who pay nothing.
    Free(Tab),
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

/// Turning clicks into requests.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChoiceSystems;

/// A player wants to buy a product or an upgrade, by its `id`.
#[derive(Event, Clone, Debug)]
pub struct BuyRequest {
    pub player: Entity,
    pub product: String,
    /// The hotbar slot the number key named.
    pub slot: Option<u16>,
}

/// A player asks a keeper for a menu.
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
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn choices(
    mut commands: Commands,
    mut clicks: EventReader<ClickSlotEvent>,
    matches: Query<&Match, Without<Despawned>>,
    open_menus: Query<(&OpenInventory, &Player), Without<Despawned>>,
    mut menus: Query<&mut Menu, Without<Despawned>>,
    mut profiles: Query<&mut Profile>,
    mut buys: EventWriter<BuyRequest>,
) {
    for event in clicks.read() {
        let Ok((open, player)) = open_menus.get(event.client) else {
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
        if menu.page == Page::Tracker {
            commands.entity(event.client).insert(Tracking(slot.into()));
            commands.entity(event.client).remove::<OpenInventory>();
            continue;
        }
        let Some(game) = player.match_id.and_then(|id| matches.get(id).ok()) else {
            continue;
        };
        let shop = &*game.shop;
        let tab = match menu.page {
            Page::Upgrades => {
                if let Some(id) = upgrades::chosen(shop, slot) {
                    request(id);
                }
                continue;
            }
            Page::Items(tab) => tab,
            Page::Place(product) => {
                let product = shop.items.get(product).map(|p| p.id.as_str());
                let index = ITEM_SLOTS.iter().position(|&shown| shown == slot);
                if let (Some(index), Ok(mut profile)) = (index, profiles.get_mut(event.client)) {
                    set_quick(shop, &mut profile.quick_buy, index, product);
                }
                if index.is_some() || slot == BACK_SLOT {
                    menu.page = Page::Items(Tab::QuickBuy);
                }
                continue;
            }
            Page::Free(_) | Page::Tracker => continue, // Given by `free`.
        };
        if let Some((chosen, ..)) = top_row(shop, QUICK_BUY).get(usize::from(slot)) {
            menu.page = Page::Items(*chosen);
            continue;
        }
        let Some(index) = ITEM_SLOTS.iter().position(|&shown| shown == slot) else {
            continue;
        };
        let profile = profiles.get(event.client).ok();
        let quick = profile.map_or(&[][..], |p| &p.quick_buy);
        let Some(product) = page(shop, tab, quick)[index] else {
            continue;
        };
        if event.mode != ClickMode::ShiftClick {
            request(&shop.items[product].id);
        } else if tab != Tab::QuickBuy {
            menu.page = Page::Place(product);
        } else if let Ok(mut profile) = profiles.get_mut(event.client) {
            set_quick(shop, &mut profile.quick_buy, index, None);
        }
    }
}

/// Puts a product at a place of the Quick Buy page, or frees the place. A
/// product that was on the page already moves.
fn set_quick(shop: &Shop, quick: &mut Vec<Option<String>>, index: usize, product: Option<&str>) {
    if quick.is_empty() {
        let ids = shop.quick_buy.iter();
        *quick = ids
            .map(|place| Some(shop.items[(*place)?].id.clone()))
            .collect();
    }
    quick.resize(ITEM_SLOTS.len(), None);
    for place in quick.iter_mut() {
        if product.is_some() && place.as_deref() == product {
            *place = None;
        }
    }
    quick[index] = product.map(str::to_owned);
}

fn open_menu(
    mut commands: Commands,
    texts: Res<Texts>,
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
                let text = texts.say(Say::MsgTooFar, &[]);
                replies.send(Reply::to_player(request.player, text));
            }
            continue;
        };
        let (kind, title, page) = if request.upgrades {
            (InventoryKind::Generic9x5, "Team Upgrades", Page::Upgrades)
        } else {
            let page = Page::Items(Tab::QuickBuy);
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
        let prices = game.mode.prices();
        let look = Look {
            shop: &game.shop,
            prices,
            inventory,
            gear: gear.copied().unwrap_or_default(),
            color: game.base(seat.team).color,
            quick: profile.map_or(&[][..], |p| &p.quick_buy),
        };
        let slots = match menu.page {
            Page::Items(tab) => look.items(tab),
            Page::Place(product) => look.place(product),
            Page::Free(tab) => free::menu(look.shop, tab, &look.gear, look.color),
            Page::Tracker => utility::tracker_menu(game, seat.team),
            Page::Upgrades => {
                let upgrades = &game.teams[seat.team].upgrades;
                upgrades::menu(upgrades, &game.shop, prices, inventory)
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
    matches: Query<&Match, Without<Despawned>>,
    mut requests: EventReader<BuyRequest>,
    mut clients: Query<(PlayerQuery, Option<&mut Gear>), Without<Despawned>>,
    mut bought: EventWriter<Purchased>,
    mut refused: EventWriter<PurchaseRefused>,
) {
    for request in requests.read() {
        let id = request.product.as_str();
        let player = request.player;
        let Ok((mut entry, gear)) = clients.get_mut(player) else {
            continue;
        };
        let mut refuse = |refusal| {
            refused.send(PurchaseRefused { player, refusal });
        };
        let game = entry.player.match_id.and_then(|id| matches.get(id).ok());
        let Some(game) = game else {
            refuse(Refusal::TooFar);
            continue;
        };
        if upgrades::sold(&game.shop, id) {
            continue; // By `upgrades`.
        }
        let Some(product) = game.shop.find(id) else {
            refuse(Refusal::Unknown);
            continue;
        };
        let product = &game.shop.items[product];
        let seat = at_shop(&entry.player, entry.position.0, game, false);
        let (Some(seat), Some(mut gear)) = (seat, gear) else {
            refuse(Refusal::TooFar);
            continue;
        };
        let prices = game.mode.prices();
        let result = purchase(
            product,
            |cost| cost.at(prices),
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
                    product: product.id.clone(),
                    name: product.name.clone(),
                });
            }
            Err(refusal) => refuse(refusal),
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    free::plugin(app);
    app.add_event::<BuyRequest>()
        .add_event::<OpenShop>()
        .add_command(CommandSpec::new("items", Permission::Admin, Args::Nothing))
        .add_systems(Update, close_menus.in_set(GameSet::Input))
        .add_systems(
            Update,
            (choices, open_menu)
                .chain()
                .in_set(ChoiceSystems)
                .in_set(GameSet::Act),
        )
        .add_systems(Update, buy.in_set(GameSet::Act).after(ChoiceSystems))
        .add_systems(Update, refresh.in_set(GameSet::Present));
}

#[cfg(test)]
mod tests;
