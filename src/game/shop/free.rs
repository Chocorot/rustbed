//! `/items`: a shop where everything is free, for ops. It gives what the game
//! has and nothing else, unlike the creative mode. A match in which something
//! was taken counts for nobody.

use super::*;
use crate::config::Settings;
use crate::game::commands::is_admin;

/// The usual categories, with the resources in place of Quick Buy.
const TABS: [(Category, &str, ItemKind); 8] = {
    let mut tabs = CATEGORIES;
    tabs[0] = (Category::Resources, "Resources", ItemKind::Emerald);
    tabs
};

const RESOURCES: [Product; 4] = [
    resource("iron", "Iron", ItemKind::IronIngot),
    resource("gold", "Gold", ItemKind::GoldIngot),
    resource("diamond", "Diamond", ItemKind::Diamond),
    resource("emerald", "Emerald", ItemKind::Emerald),
];

const fn resource(id: &'static str, name: &'static str, item: ItemKind) -> Product {
    product(id, name, Category::Resources, Items(item, 64))
}

/// What each category offers, one for each of `ITEM_SLOTS`.
fn products(category: Category) -> impl Iterator<Item = &'static Product> {
    RESOURCES
        .iter()
        .chain(&PRODUCTS)
        .filter(move |product| product.category == category)
}

/// The menu as one player sees it.
pub(super) fn menu(category: Category, gear: &Gear, color: TeamColor) -> Vec<ItemStack> {
    let mut slots = tabs(&TABS, category);
    for (product, &slot) in products(category).zip(&ITEM_SLOTS) {
        let mut lines = wrap(about(product.id));
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(if price_name(product, gear).is_some() {
            "§eClick to take!".into()
        } else {
            "§aUNLOCKED".into()
        });
        let mut icon = stack(product, gear, color);
        describe(&mut icon, product.name, "green", &lines);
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
        let page = Page::Free(Category::Resources);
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
        let Page::Free(category) = menu.page else {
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
        if let Some(&(chosen, ..)) = TABS.get(usize::from(slot)) {
            menu.page = Page::Free(chosen);
            continue;
        }
        let Some(hotbar) = chosen_slot(event) else {
            continue;
        };
        let index = ITEM_SLOTS.iter().position(|&shown| shown == slot);
        let Some(product) = index.and_then(|index| products(category).nth(index)) else {
            continue;
        };
        let nothing = Price {
            currency: Currency::Iron,
            amount: 0,
            team_amount: None,
        };
        let color = game.base(seat.team).color;
        let price = |_: &str| Some(nothing);
        match purchase(product, price, &entry.inventory, *gear, color, hotbar) {
            Ok((after, owned)) => {
                replace(&mut entry.inventory, &after);
                *gear = owned;
                bought.send(Purchased {
                    player,
                    product: product.id,
                    name: product.name,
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
