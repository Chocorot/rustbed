//! Team upgrades: what a team owns, and the menu that sells them.

use valence::inventory::{ClickSlotEvent, OpenInventory};
use valence::prelude::*;

use super::matches::Match;
use super::player::{Player, PlayerQuery};
use super::shop::{self, BuyRequest, OpenShop};
use super::signals::{PurchaseRefused, Refusal, Reloaded, UpgradeBought};
use super::{items, GameSet};
use crate::config::Gameplay;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Upgrades {
    /// Faster iron and gold.
    pub forge: bool,
    /// Stronger sword hits.
    pub sharpness: bool,
    /// Levels, 0 without the upgrade.
    #[allow(dead_code)] // Not sold yet.
    pub protection: u8,
    #[allow(dead_code)] // Not sold yet.
    pub haste: u8,
    #[allow(dead_code)] // Not sold yet.
    pub heal_pool: bool,
    #[allow(dead_code)] // Not sold yet.
    pub dragon_buff: bool,
}

pub struct Upgrade {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: ItemKind,
    owned: fn(&mut Upgrades) -> &mut bool,
}

pub const UPGRADES: [Upgrade; 2] = [
    Upgrade {
        id: "forge",
        name: "Iron Forge",
        icon: ItemKind::Furnace,
        owned: |upgrades| &mut upgrades.forge,
    },
    Upgrade {
        id: "sharpness",
        name: "Sharpened Swords",
        icon: ItemKind::IronSword,
        owned: |upgrades| &mut upgrades.sharpness,
    },
];

#[derive(Resource)]
struct Menu(Entity);

fn contents(gameplay: &Gameplay) -> Inventory {
    let products = UPGRADES.iter().map(|upgrade| {
        let price = gameplay.price(upgrade.id).expect("every upgrade has one");
        (upgrade.name, upgrade.icon, price)
    });
    shop::menu("Team Upgrades", products)
}

fn setup(mut commands: Commands, gameplay: Res<Gameplay>) {
    let menu = commands.spawn(contents(&gameplay)).id();
    commands.insert_resource(Menu(menu));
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
        shop::relabel(&mut inventory, &contents(&gameplay));
    }
}

fn clicks(
    menu: Res<Menu>,
    mut clicks: EventReader<ClickSlotEvent>,
    open_menus: Query<&OpenInventory, (With<Player>, Without<Despawned>)>,
    mut buys: EventWriter<BuyRequest>,
) {
    for event in clicks.read() {
        let in_menu = open_menus
            .get(event.client)
            .is_ok_and(|open| open.entity == menu.0);
        let upgrade = shop::clicked(event).and_then(|slot| UPGRADES.get(slot));
        if let Some(upgrade) = upgrade.filter(|_| in_menu) {
            buys.send(BuyRequest {
                player: event.client,
                product: upgrade.id.to_owned(),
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
) {
    for request in wanted.read().filter(|request| request.upgrades) {
        let Ok(mut entry) = clients.get_mut(request.player) else {
            continue;
        };
        let game = entry.player.match_id.and_then(|id| matches.get(id).ok());
        let here =
            game.is_some_and(|g| shop::at_shop(&entry.player, entry.position.0, g, true).is_some());
        if here {
            shop::open(&mut commands, request.player, &mut entry, menu.0);
        }
    }
}

fn buy(
    gameplay: Res<Gameplay>,
    mut matches: Query<&mut Match, Without<Despawned>>,
    mut requests: EventReader<BuyRequest>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut bought: EventWriter<UpgradeBought>,
    mut refused: EventWriter<PurchaseRefused>,
) {
    for request in requests.read() {
        let Some(upgrade) = UPGRADES.iter().find(|u| u.id == request.product) else {
            continue; // Sold by `shop`.
        };
        let player = request.player;
        let Ok(mut entry) = clients.get_mut(player) else {
            continue;
        };
        let mut refuse = |refusal| {
            refused.send(PurchaseRefused { player, refusal });
        };
        let id = entry.player.match_id;
        let game = id.and_then(|id| matches.get_mut(id).ok());
        let seat = game.and_then(|game| {
            shop::at_shop(&entry.player, entry.position.0, &game, true).map(|seat| (game, seat))
        });
        let Some((mut game, seat)) = seat else {
            refuse(Refusal::TooFar);
            continue;
        };
        let price = gameplay.price(upgrade.id).expect("every upgrade has one");
        let currency = items::currency(price.currency);
        if items::balance(&entry.inventory, currency) < u16::from(price.amount as u8) {
            refuse(Refusal::CannotAfford(shop::cost(price)));
            continue;
        }
        let owned = (upgrade.owned)(&mut game.teams[seat.team].upgrades);
        if *owned {
            refuse(Refusal::AlreadyOwned);
            continue;
        }
        *owned = true;
        items::spend(&mut entry.inventory, currency, price.amount);
        bought.send(UpgradeBought {
            id: seat.id,
            team: seat.team,
            player,
            upgrade: upgrade.id,
            name: upgrade.name,
        });
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Startup, setup)
        .add_systems(
            Update,
            (clicks, open_menu, buy).chain().in_set(GameSet::Act),
        )
        .add_systems(Update, reprice.in_set(GameSet::Present));
}
