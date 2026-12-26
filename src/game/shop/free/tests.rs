use super::{products, top_row, FIRST};
use crate::config::Shop;
use crate::game::items::{self, Gear};
use crate::game::shop::{Tab, ITEM_SLOTS};
use crate::game::signals::{PurchaseRefused, Purchased, Refusal};
use crate::game::support::*;

fn press(app: &mut App, entity: Entity, client: &mut MockClientHelper, slot: u16) {
    client.send(&click(app, entity, slot as i16, 0, ClickMode::Click));
    tick(app, 2);
}

fn is_open(app: &App, entity: Entity) -> bool {
    app.world().get::<OpenInventory>(entity).is_some()
}

#[test]
fn every_item_can_be_taken_for_nothing() {
    let mut app = setup(true);
    let [(first, mut client, _), (second, mut other, _)] = solo(&mut app);
    let mut settings = app.world_mut().resource_mut::<Settings>();
    settings.admins.push("First".into());
    record::<Purchased>(&mut app);
    record::<PurchaseRefused>(&mut app);
    command(&mut other, "items");
    command(&mut client, "items");
    tick(&mut app, 2);
    assert!(is_open(&app, first));
    assert!(!is_open(&app, second));
    assert!(!round(&app, Mode::Solo).unranked);

    let mut taken = Vec::new();
    let shop = Shop::default();
    let row = top_row(&shop, FIRST);
    for (column, &(tab, ..)) in row.iter().enumerate() {
        press(&mut app, first, &mut client, column as u16);
        for (index, product) in products(&shop, tab).into_iter().enumerate() {
            // Room for each, without the items of the one before.
            for slot in items::storage() {
                give(&mut app, first, slot, ItemKind::Air, 0);
            }
            press(&mut app, first, &mut client, ITEM_SLOTS[index]);
            taken.push(product.id.clone());
        }
    }
    assert_eq!(taken.len(), shop.items.len() + 4);
    let bought: Vec<_> = recorded::<Purchased>(&app)
        .iter()
        .map(|p| p.product.clone())
        .collect();
    assert_eq!(bought, taken);
    assert!(recorded::<PurchaseRefused>(&app).is_empty());
    assert!(round(&app, Mode::Solo).unranked);
    let gear = app.world().get::<Gear>(first).unwrap();
    assert_eq!((gear.pickaxe, gear.axe, gear.shears), (1, 1, true));

    for slot in items::storage() {
        give(&mut app, first, slot, ItemKind::OakPlanks, 64);
    }
    press(&mut app, first, &mut client, 0);
    press(&mut app, first, &mut client, ITEM_SLOTS[0]);
    let refused = recorded::<PurchaseRefused>(&app);
    assert_eq!(refused.last().unwrap().refusal, Refusal::NoRoom);
    assert!(row.iter().all(|(tab, ..)| *tab != Tab::QuickBuy));
}

#[test]
fn a_number_key_picks_the_slot_and_a_lost_right_closes_the_menu() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    let mut settings = app.world_mut().resource_mut::<Settings>();
    settings.admins.push("First".into());
    command(&mut client, "items");
    tick(&mut app, 2);
    hush([&mut client]);
    let slot = ITEM_SLOTS[3] as i16;
    client.send(&click(&app, first, slot, 4, ClickMode::Hotbar));
    tick(&mut app, 2);
    assert_eq!(item(&app, first, 40), (ItemKind::Emerald, 64));
    let sounds = heard(&mut client);
    assert!(
        !sounds.iter().any(|sound| sound.contains("click")),
        "{sounds:?}"
    );

    app.world_mut().resource_mut::<Settings>().admins.clear();
    let slot = ITEM_SLOTS[2] as i16;
    client.send(&click(&app, first, slot, 5, ClickMode::Hotbar));
    tick(&mut app, 2);
    assert!(!is_open(&app, first));
    assert_ne!(item(&app, first, 41).0, ItemKind::Diamond);
}

#[test]
fn the_menu_is_only_for_a_running_match() {
    let mut app = setup(true);
    let (first, mut client) = connect(&mut app, "First");
    let mut settings = app.world_mut().resource_mut::<Settings>();
    settings.admins.push("First".into());
    tick(&mut app, 2);
    command(&mut client, "items");
    tick(&mut app, 2);
    assert!(!is_open(&app, first));
}
