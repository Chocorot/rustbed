//! `/items`: a shop where everything is free, for ops. It gives what the game
//! has and nothing else, unlike the creative mode. A match in which something
//! was taken counts for nobody.

use std::sync::LazyLock;

use super::*;
use crate::config::Settings;
use crate::game::commands::is_admin;

/// In place of Quick Buy.
const FIRST: (Tab, &str, ItemKind) = (Tab::Resources, "Resources", ItemKind::Emerald);

/// The resources, 64 of each.
static RESOURCES: LazyLock<Vec<Product>> = LazyLock::new(|| {
    let resource = |(id, name, item): (&str, &str, ItemKind)| Product {
        id: id.to_owned(),
        name: name.to_owned(),
        text: String::new(),
        category: 0,
        goods: Goods::Items(item, 64),
        enchantments: Vec::new(),
        own_name: false,
        costs: vec![Cost {
            price: NOTHING,
            team: None,
        }],
    };
    [
        ("iron", "Iron", ItemKind::IronIngot),
        ("gold", "Gold", ItemKind::GoldIngot),
        ("diamond", "Diamond", ItemKind::Diamond),
        ("emerald", "Emerald", ItemKind::Emerald),
    ]
    .map(resource)
    .into()
});

const NOTHING: Price = Price {
    currency: Currency::Iron,
    amount: 0,
};

/// What each page offers, one for each of `ITEM_SLOTS`.
fn products(shop: &Shop, tab: Tab) -> Vec<&Product> {
    match tab {
        Tab::Resources => RESOURCES.iter().collect(),
        _ => {
            let page = page(shop, tab, &[]).into_iter().flatten();
            page.map(|index| &shop.items[index]).collect()
        }
    }
}

/// The menu as one player sees it.
pub(super) fn menu(shop: &Shop, tab: Tab, gear: &Gear, color: TeamColor) -> Vec<ItemStack> {
    let mut slots = tabs(&top_row(shop, FIRST), tab);
    for (product, &slot) in products(shop, tab).into_iter().zip(&ITEM_SLOTS) {
        let mut lines = wrap(&product.text);
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(if next_cost(product, gear).is_some() {
            "§eClick to take!".into()
        } else {
            "§aUNLOCKED".into()
        });
        let mut icon = stack(product, gear, color);
        describe(&mut icon, &product.name, "green", &lines);
        slots[usize::from(slot)] = icon;
    }
    slots
}

type Matches<'w, 's> = Query<'w, 's, &'static mut Match, Without<Despawned>>;

/// The seat of someone who is alive in a running match.
fn seat(player: &Player, matches: &Matches) -> Option<Seat> {
    let playing = |seat: &Seat| matches.get(seat.id).is_ok_and(Match::playing);
    player.alive().filter(playing)
}

fn open_items(
    mut commands: Commands,
    mut invoked: EventReader<CommandInvoked>,
    matches: Matches,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read().filter(|command| command.name == "items") {
        let player = command.sender.player();
        let entry = player.and_then(|p| Some((p, clients.get_mut(p).ok()?)));
        let found = entry.and_then(|(p, entry)| {
            let seat = seat(&entry.player, &matches)?;
            Some((p, entry, seat))
        });
        let Some((player, mut entry, seat)) = found else {
            let text = "Use /items while you are alive in a match.";
            replies.send(Reply::error(command.sender, text));
            continue;
        };
        let mut inventory = Inventory::with_title(InventoryKind::Generic9x6, "Free Items");
        inventory.readonly = true;
        let page = Page::Free(Tab::Resources);
        let menu = Menu { player, page };
        let window = commands.spawn((inventory, menu, MatchScoped(seat.id))).id();
        open(&mut commands, player, &mut entry, window);
    }
}

type Taker = (
    PlayerQuery,
    &'static mut Gear,
    &'static OpenInventory,
    &'static Username,
);

/// Gives what an op clicks.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn take(
    mut commands: Commands,
    settings: Res<Settings>,
    mut clicks: EventReader<ClickSlotEvent>,
    mut menus: Query<&mut Menu, Without<Despawned>>,
    mut matches: Matches,
    mut clients: Query<Taker, Without<Despawned>>,
    mut bought: EventWriter<Purchased>,
    mut refused: EventWriter<PurchaseRefused>,
    mut replies: EventWriter<Reply>,
) {
    for event in clicks.read() {
        let player = event.client;
        let Ok((mut entry, mut gear, open, name)) = clients.get_mut(player) else {
            continue;
        };
        let Ok(mut menu) = menus.get_mut(open.entity) else {
            continue;
        };
        let Page::Free(tab) = menu.page else {
            continue;
        };
        let Ok(slot) = u16::try_from(event.slot_id) else {
            continue;
        };
        if event.window_id == 0 || menu.player != player {
            continue;
        }
        // They may have lost the right since they opened it.
        let seat = seat(&entry.player, &matches).filter(|_| is_admin(&settings, Some(name)));
        let Some(seat) = seat else {
            commands.entity(player).remove::<OpenInventory>();
            continue;
        };
        let Ok(mut game) = matches.get_mut(seat.id) else {
            continue;
        };
        let shop = game.shop.clone();
        if let Some((chosen, ..)) = top_row(&shop, FIRST).get(usize::from(slot)) {
            menu.page = Page::Free(*chosen);
            continue;
        }
        let Some(hotbar) = chosen_slot(event) else {
            continue;
        };
        let index = ITEM_SLOTS.iter().position(|&shown| shown == slot);
        let offered = products(&shop, tab);
        let Some(product) = index.and_then(|index| offered.get(index)) else {
            continue;
        };
        let color = game.base(seat.team).color;
        match purchase(product, |_| NOTHING, &entry.inventory, *gear, color, hotbar) {
            Ok((after, owned)) => {
                replace(&mut entry.inventory, &after);
                *gear = owned;
                bought.send(Purchased {
                    player,
                    product: product.id.clone(),
                    name: product.name.clone(),
                });
                if !game.unranked {
                    game.unranked = true;
                    let text = "This match no longer counts for statistics.";
                    replies.send(Reply::to_player(player, text));
                }
            }
            Err(refusal) => {
                refused.send(PurchaseRefused { player, refusal });
            }
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (take, open_items)
            .chain()
            .in_set(ChoiceSystems)
            .in_set(GameSet::Act),
    );
}

#[cfg(test)]
mod tests;
