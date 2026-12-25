//! The item shop: its menu, the products and buying them.

use valence::inventory::{ClickSlotEvent, InventoryKind, OpenInventory};
use valence::nbt::{compound, List};
use valence::prelude::*;
use valence::protocol::packets::play::click_slot_c2s::ClickMode;

use super::commands::{self, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply};
use super::matches::Match;
use super::player::{Player, PlayerQuery, PlayerQueryItem, Seat};
use super::signals::{PurchaseRefused, Purchased, Refusal, Reloaded};
use super::upgrades::UPGRADES;
use super::{combat, items, GameSet};
use crate::arena;
use crate::config::{Currency, Gameplay, Price};

pub struct Product {
    /// The name for `/buy` and for its price in `gameplay.toml`.
    pub id: &'static str,
    pub name: &'static str,
    pub icon: ItemKind,
    pub count: i8,
}

impl Product {
    const fn new(id: &'static str, name: &'static str, icon: ItemKind, count: i8) -> Self {
        Self {
            id,
            name,
            icon,
            count,
        }
    }
}

const PRODUCTS: [Product; 9] = [
    Product::new("wool", "16 Team Wool", ItemKind::WhiteWool, 16),
    Product::new("clay", "16 Hardened Clay", ItemKind::Terracotta, 16),
    Product::new("wood", "16 Oak Planks", ItemKind::OakPlanks, 16),
    Product::new("obsidian", "4 Obsidian", ItemKind::Obsidian, 4),
    Product::new("stone_sword", "Stone Sword", ItemKind::StoneSword, 1),
    Product::new("iron_sword", "Iron Sword", ItemKind::IronSword, 1),
    Product::new("shears", "Shears", ItemKind::Shears, 1),
    Product::new("pickaxe", "Wooden Pickaxe", ItemKind::WoodenPickaxe, 1),
    Product::new(
        "diamond_pickaxe",
        "Diamond Pickaxe",
        ItemKind::DiamondPickaxe,
        1,
    ),
];

/// A price in words, such as "4 iron".
pub fn cost(price: Price) -> String {
    let currency = match price.currency {
        Currency::Iron => "iron",
        Currency::Gold => "gold",
        Currency::Diamond => "diamonds",
        Currency::Emerald => "emeralds",
    };
    format!("{} {currency}", price.amount)
}

/// A shared, read-only window that lists products with their prices.
pub fn menu<'a>(
    title: &'static str,
    products: impl Iterator<Item = (&'a str, ItemKind, Price)>,
) -> Inventory {
    let mut inventory = Inventory::with_title(InventoryKind::Generic9x1, title);
    inventory.readonly = true;
    for (slot, (name, icon, price)) in products.enumerate() {
        let name = format!(r#"{{"text":"{name}","italic":false}}"#);
        let lore = format!(r#"{{"text":"{}","italic":false}}"#, cost(price));
        let display = compound!("Name" => name, "Lore" => List::String(vec![lore]));
        let stack = ItemStack::new(icon, 1, Some(compound!("display" => display)));
        inventory.set_slot(slot as u16, stack);
    }
    inventory
}

pub fn open(commands: &mut Commands, entity: Entity, entry: &mut PlayerQueryItem, menu: Entity) {
    combat::clear_block(entry);
    commands.entity(entity).insert(OpenInventory::new(menu));
}

/// The product a player clicked in a menu.
pub fn clicked(event: &ClickSlotEvent) -> Option<usize> {
    let buys = event.window_id != 0
        && matches!(event.mode, ClickMode::Click | ClickMode::ShiftClick)
        && event.button == 0;
    usize::try_from(event.slot_id).ok().filter(|_| buys)
}

/// A player wants to buy, by `/buy` name.
#[derive(Event, Clone, Debug)]
pub struct BuyRequest {
    pub player: Entity,
    pub product: String,
}

/// A player asks a keeper, or `/shop`, for a menu.
#[derive(Event, Clone, Copy, Debug)]
pub struct OpenShop {
    pub player: Entity,
    pub upgrades: bool,
}

/// The seat of a player who stands at a keeper of their own base.
pub fn at_shop(player: &Player, position: DVec3, game: &Match, upgrades: bool) -> Option<Seat> {
    player.alive().filter(|seat| {
        let keeper = game.base(seat.team).keeper(upgrades);
        game.playing() && position.distance_squared(arena::feet(keeper)) <= 16.0
    })
}

#[derive(Resource)]
struct Menu(Entity);

fn contents(gameplay: &Gameplay) -> Inventory {
    let products = PRODUCTS.iter().map(|product| {
        let price = gameplay.price(product.id).expect("every product has one");
        (product.name, product.icon, price)
    });
    menu("Item Shop", products)
}

fn setup(mut commands: Commands, gameplay: Res<Gameplay>) {
    let menu = commands.spawn(contents(&gameplay)).id();
    commands.insert_resource(Menu(menu));
}

/// Writes the new prices into a menu, which players may have open.
pub fn relabel(menu: &mut Inventory, new: &Inventory) {
    for slot in 0..new.slot_count() {
        menu.set_slot(slot, new.slot(slot).clone());
    }
}

fn reprice(
    mut reloaded: EventReader<Reloaded>,
    gameplay: Res<Gameplay>,
    menu: Res<Menu>,
    mut menus: Query<&mut Inventory>,
) {
    if reloaded.read().count() == 0 {
        return;
    }
    if let Ok(mut inventory) = menus.get_mut(menu.0) {
        relabel(&mut inventory, &contents(&gameplay));
    }
}

/// Turns `/shop`, `/buy` and clicks into requests.
fn requests(
    menu: Res<Menu>,
    mut invoked: EventReader<CommandInvoked>,
    mut clicks: EventReader<ClickSlotEvent>,
    open_menus: Query<&OpenInventory, (With<Player>, Without<Despawned>)>,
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
                });
            }
            _ => {}
        }
    }
    for event in clicks.read() {
        let in_menu = open_menus
            .get(event.client)
            .is_ok_and(|open| open.entity == menu.0);
        let product = clicked(event).and_then(|slot| PRODUCTS.get(slot));
        if let Some(product) = product.filter(|_| in_menu) {
            buys.send(BuyRequest {
                player: event.client,
                product: product.id.to_owned(),
            });
        }
    }
}

fn open_menu(
    mut commands: Commands,
    menu: Res<Menu>,
    matches: Query<&Match, Without<Despawned>>,
    mut wanted: EventReader<OpenShop>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut replies: EventWriter<Reply>,
) {
    for request in wanted.read().filter(|request| !request.upgrades) {
        let Ok(mut entry) = clients.get_mut(request.player) else {
            continue;
        };
        let game = entry.player.match_id.and_then(|id| matches.get(id).ok());
        let here =
            game.is_some_and(|g| at_shop(&entry.player, entry.position.0, g, false).is_some());
        if here {
            open(&mut commands, request.player, &mut entry, menu.0);
        } else {
            let text = "Use /shop at your base's item shop.";
            replies.send(Reply::to_player(request.player, text));
        }
    }
}

fn buy(
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    mut requests: EventReader<BuyRequest>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut bought: EventWriter<Purchased>,
    mut refused: EventWriter<PurchaseRefused>,
) {
    for request in requests.read() {
        let id = request.product.as_str();
        if UPGRADES.iter().any(|upgrade| upgrade.id == id) {
            continue; // Sold by `upgrades`.
        }
        let player = request.player;
        let Ok(mut entry) = clients.get_mut(player) else {
            continue;
        };
        let mut refuse = |refusal| {
            refused.send(PurchaseRefused { player, refusal });
        };
        let Some(product) = PRODUCTS.iter().find(|product| product.id == id) else {
            refuse(Refusal::Unknown);
            continue;
        };
        let game = entry.player.match_id.and_then(|id| matches.get(id).ok());
        let seat = game.and_then(|game| {
            at_shop(&entry.player, entry.position.0, game, false).map(|seat| (game, seat))
        });
        let Some((game, seat)) = seat else {
            refuse(Refusal::TooFar);
            continue;
        };
        let price = gameplay.price(product.id).expect("every product has one");
        let currency = items::currency(price.currency);
        if items::balance(&entry.inventory, currency) < u16::from(price.amount as u8) {
            refuse(Refusal::CannotAfford(cost(price)));
            continue;
        }
        let kind = if product.id == "wool" {
            game.base(seat.team).wool().0
        } else {
            product.icon
        };
        // A better sword takes the place of the worse one.
        let replaced = (9..=44)
            .find(|&slot| items::is_sword(entry.inventory.slot(slot).item))
            .filter(|&slot| {
                let held = entry.inventory.slot(slot).item;
                items::is_sword(kind)
                    && items::sword_damage(&gameplay, held) < items::sword_damage(&gameplay, kind)
            });
        if let Some(slot) = replaced {
            entry
                .inventory
                .set_slot(slot, ItemStack::new(kind, 1, None));
        } else if items::room(&entry.inventory, kind) < i32::from(product.count) {
            refuse(Refusal::NoRoom);
            continue;
        } else {
            items::store(&mut entry.inventory, kind, product.count);
        }
        items::spend(&mut entry.inventory, currency, price.amount);
        bought.send(Purchased {
            player,
            product: product.id,
            name: product.name,
        });
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<BuyRequest>()
        .add_event::<OpenShop>()
        .add_command(CommandSpec::simple("shop", "/shop", Permission::Everyone))
        .add_command(CommandSpec {
            name: "buy",
            usage: "/buy <item>",
            permission: Permission::Everyone,
            args: commands::Args::Word("item"),
        })
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (requests, open_menu, buy).chain().in_set(GameSet::Act),
        )
        // After the commands of the tick, which include `reload`.
        .add_systems(Update, reprice.in_set(GameSet::Present));
}

#[cfg(test)]
mod tests;
