use super::{Category, ITEM_SLOTS};
use crate::config::Currency;
use crate::game::items::{self, Gear};
use crate::game::signals::{PurchaseRefused, Refusal};
use crate::game::stats::Profile;
use crate::game::support::*;

/// What the player's menu shows in a slot.
fn shown(app: &App, entity: Entity, slot: u16) -> ItemStack {
    let open = app.world().get::<OpenInventory>(entity).unwrap();
    let menu = app.world().get::<Inventory>(open.entity).unwrap();
    menu.slot(slot).clone()
}

fn press(app: &mut App, entity: Entity, client: &mut MockClientHelper, slot: u16, mode: ClickMode) {
    let button = if mode == ClickMode::Hotbar { 2 } else { 0 };
    client.send(&click(app, entity, slot as i16, button, mode));
    tick(app, 2);
}

fn category(app: &mut App, entity: Entity, client: &mut MockClientHelper, category: Category) {
    let column = super::CATEGORIES.iter().position(|c| c.0 == category);
    press(
        app,
        entity,
        client,
        column.unwrap() as u16,
        ClickMode::Click,
    );
}

#[test]
fn a_purchase_uses_every_free_place() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    move_player(&mut app, first, arena::feet(base.shop));
    for slot in 9..45 {
        give(&mut app, first, slot, ItemKind::OakPlanks, 64);
    }
    give(&mut app, first, 9, ItemKind::IronIngot, 8);
    give(&mut app, first, 20, base.wool().0, 55);
    give(&mut app, first, 38, base.wool().0, 57);
    open_shop(&mut app, first, false);
    tick(&mut app, 2);
    press(
        &mut app,
        first,
        &mut client,
        ITEM_SLOTS[0],
        ClickMode::Click,
    );
    assert_eq!(item(&app, first, 38), (base.wool().0, 64));
    assert_eq!(item(&app, first, 20), (base.wool().0, 64));
    assert_eq!(item(&app, first, 9), (ItemKind::IronIngot, 4));
}

#[test]
fn a_number_key_buys_into_its_slot_and_moves_what_was_there() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    record::<PurchaseRefused>(&mut app);
    visit(&mut app, first, false);
    give(&mut app, first, 9, ItemKind::IronIngot, 40);
    give(&mut app, first, 38, ItemKind::OakPlanks, 5);
    // Key 3 is the third hotbar slot, where the planks are.
    press(
        &mut app,
        first,
        &mut client,
        ITEM_SLOTS[0],
        ClickMode::Hotbar,
    );
    assert_eq!(item(&app, first, 38).1, 16);
    assert!(items::placed_block(item(&app, first, 38).0).is_some());
    assert_eq!(item(&app, first, 37), (ItemKind::OakPlanks, 5));
    assert_eq!(item(&app, first, 9), (ItemKind::IronIngot, 36));

    // With nowhere to move the sword, nothing happens.
    for slot in 9..45 {
        give(&mut app, first, slot, ItemKind::OakPlanks, 64);
    }
    give(&mut app, first, 9, ItemKind::IronIngot, 64);
    let before: Vec<_> = (9..45).map(|slot| stack(&app, first, slot)).collect();
    press(
        &mut app,
        first,
        &mut client,
        ITEM_SLOTS[0],
        ClickMode::Hotbar,
    );
    let after: Vec<_> = (9..45).map(|slot| stack(&app, first, slot)).collect();
    assert_eq!(before, after);
    assert_eq!(
        recorded::<PurchaseRefused>(&app)[0].refusal,
        Refusal::NoRoom
    );
}

#[test]
fn quick_buy_is_changed_by_shift_clicks_and_kept_in_the_profile() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    visit(&mut app, first, false);
    // Shift-click on the Quick Buy page takes the wool off.
    press(
        &mut app,
        first,
        &mut client,
        ITEM_SLOTS[0],
        ClickMode::ShiftClick,
    );
    let quick = |app: &App| app.world().get::<Profile>(first).unwrap().quick_buy.clone();
    assert_eq!(quick(&app)[0], None);
    let pane = |app: &App, slot| shown(app, first, slot).item == ItemKind::RedStainedGlassPane;
    assert!(pane(&app, ITEM_SLOTS[0]));
    // A click there buys nothing and changes nothing.
    press(
        &mut app,
        first,
        &mut client,
        ITEM_SLOTS[0],
        ClickMode::Click,
    );
    assert_eq!(quick(&app)[0], None);

    // Shift-click in a category asks for the place, and a click there puts it.
    let add = |app: &mut App, client: &mut MockClientHelper, item: usize, place: usize| {
        category(app, first, client, Category::Blocks);
        press(app, first, client, ITEM_SLOTS[item], ClickMode::ShiftClick);
        assert_eq!(shown(app, first, super::BACK_SLOT).item, ItemKind::Arrow);
        press(app, first, client, ITEM_SLOTS[place], ClickMode::Click);
    };
    add(&mut app, &mut client, 6, 0);
    assert_eq!(quick(&app)[0].as_deref(), Some("obsidian"));
    assert_eq!(
        shown(&app, first, ITEM_SLOTS[0]).item,
        ItemKind::Obsidian,
        "the Quick Buy page is shown again"
    );
    // What is there already is replaced, and what moves leaves its old place.
    add(&mut app, &mut client, 6, 3);
    assert_eq!(quick(&app)[0], None);
    assert_eq!(quick(&app)[3].as_deref(), Some("obsidian"));
    // The arrow goes back without a change.
    let before = quick(&app);
    category(&mut app, first, &mut client, Category::Blocks);
    press(
        &mut app,
        first,
        &mut client,
        ITEM_SLOTS[1],
        ClickMode::ShiftClick,
    );
    press(
        &mut app,
        first,
        &mut client,
        super::BACK_SLOT,
        ClickMode::Click,
    );
    assert_eq!(quick(&app), before);
    assert!(pane(&app, ITEM_SLOTS[0]));
}

#[test]
fn the_menu_shows_what_can_be_afforded_and_is_removed_when_closed() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    visit(&mut app, first, false);
    let lore = |app: &App| format!("{:?}", shown(app, first, ITEM_SLOTS[0]).nbt);
    assert!(lore(&app).contains("You don't have enough Iron!"));
    give(&mut app, first, 9, ItemKind::IronIngot, 4);
    tick(&mut app, 1);
    assert!(lore(&app).contains("Click to purchase!"));

    app.world_mut()
        .resource_mut::<Gameplay>()
        .prices
        .0
        .get_mut("wool")
        .unwrap()
        .currency = Currency::Gold;
    tick(&mut app, 1);
    assert!(lore(&app).contains("§64 Gold"));

    let window = app.world().get::<OpenInventory>(first).unwrap().entity;
    client.send(&CloseHandledScreenC2s { window_id: 1 });
    tick(&mut app, 3);
    assert!(app.world().get_entity(window).is_none());
}

#[test]
fn two_purchases_in_a_tick_cannot_spend_the_same_iron() {
    let mut app = setup(true);
    let [(first, _client, base), _] = solo(&mut app);
    move_player(&mut app, first, arena::feet(base.shop));
    give(&mut app, first, 9, ItemKind::IronIngot, 4);
    buy(&mut app, first, "wool");
    buy(&mut app, first, "wool");
    tick(&mut app, 2);
    let inventory = app.world().get::<Inventory>(first).unwrap();
    assert_eq!(items::balance(inventory, base.wool().0), 16);
    assert_eq!(items::balance(inventory, ItemKind::IronIngot), 0);
}

#[test]
fn swords_replace_worse_ones_and_the_wooden_one_comes_back() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    move_player(&mut app, first, arena::feet(base.shop));
    give(&mut app, first, 9, ItemKind::IronIngot, 10);
    buy(&mut app, first, "stone_sword");
    tick(&mut app, 2);
    assert_eq!(item(&app, first, 36), (ItemKind::StoneSword, 1));
    let swords = |app: &App| {
        let inventory = app.world().get::<Inventory>(first).unwrap();
        items::balance(inventory, ItemKind::WoodenSword)
    };
    assert_eq!(swords(&app), 0);
    // Throwing the bought sword away brings the wooden one back.
    client.send(&PlayerActionC2s {
        action: PlayerAction::DropItem,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(0),
    });
    tick(&mut app, 2);
    assert_eq!(swords(&app), 1);
    assert_eq!(thrown(&mut app).len(), 1);
    // The wooden sword itself cannot be thrown away.
    let held = app.world().get::<Inventory>(first).unwrap();
    let slot = (36..45)
        .find(|&slot| held.slot(slot).item == ItemKind::WoodenSword)
        .unwrap();
    client.send(&UpdateSelectedSlotC2s { slot: slot - 36 });
    client.send(&PlayerActionC2s {
        action: PlayerAction::DropItem,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(0),
    });
    tick(&mut app, 3);
    assert_eq!(swords(&app), 1);
    assert_eq!(thrown(&mut app).len(), 1);
}

#[test]
fn armor_and_tools_stay_and_tools_lose_a_tier_at_death() {
    let mut app = setup(true);
    let [(first, _client, base), _] = solo(&mut app);
    move_player(&mut app, first, arena::feet(base.shop));
    give(&mut app, first, 9, ItemKind::GoldIngot, 64);
    give(&mut app, first, 10, ItemKind::IronIngot, 64);
    for line in ["iron_armor", "pickaxe", "pickaxe", "shears"] {
        buy(&mut app, first, line);
        tick(&mut app, 2);
    }
    let pickaxes = |app: &App| {
        let inventory = app.world().get::<Inventory>(first).unwrap();
        [ItemKind::WoodenPickaxe, ItemKind::IronPickaxe].map(|kind| items::balance(inventory, kind))
    };
    assert_eq!(pickaxes(&app), [0, 1]);
    assert_eq!(item(&app, first, 8), (ItemKind::IronBoots, 1));
    let dyed = format!("{:?}", stack(&app, first, 5).nbt);
    assert!(dyed.contains("color") && dyed.contains("Unbreakable"));

    record::<PurchaseRefused>(&mut app);
    buy(&mut app, first, "chain_armor");
    tick(&mut app, 2);
    assert_eq!(
        recorded::<PurchaseRefused>(&app)[0].refusal,
        Refusal::AlreadyOwned
    );

    move_player(&mut app, first, DVec3::new(0.0, 30.0, 0.0));
    tick(&mut app, RESPAWN_DELAY + 3);
    assert_eq!(player(&app, first).life, Life::Alive);
    assert_eq!(pickaxes(&app), [1, 0]);
    assert_eq!(item(&app, first, 8), (ItemKind::IronBoots, 1));
    let inventory = app.world().get::<Inventory>(first).unwrap();
    assert_eq!(items::balance(inventory, ItemKind::Shears), 1);
    assert_eq!(app.world().get::<Gear>(first).unwrap().pickaxe, 1);
}

/// The slots of the armor are not in the shop's window, and Valence sends only
/// those that are.
#[test]
fn armor_bought_in_an_open_shop_shows_at_once() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    give(&mut app, first, 9, ItemKind::GoldIngot, 64);
    give(&mut app, first, 10, ItemKind::Diamond, 64);
    let boots = |client: &mut MockClientHelper| {
        let frames = client.collect_received().0;
        let windows = frames.iter().filter(|frame| frame.id == InventoryS2c::ID);
        let mut own = windows
            .map(|frame| frame.decode::<InventoryS2c<'_>>().unwrap())
            .filter(|packet| packet.window_id == 0);
        own.next_back().map(|packet| packet.slots[8].clone())
    };
    visit(&mut app, first, false);
    buy(&mut app, first, "iron_armor");
    tick(&mut app, 2);
    let worn = boots(&mut client).expect("nothing sent");
    assert_eq!(worn.item, ItemKind::IronBoots);

    visit(&mut app, first, true);
    buy(&mut app, first, "protection");
    tick(&mut app, 2);
    let worn = boots(&mut client).expect("nothing sent");
    assert_eq!(items::enchantment(&worn, "protection"), 1);
}

#[test]
fn armor_cannot_be_taken_off() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    let boots = stack(&app, first, 8);
    let mut packet = click(&app, first, 8, 0, ClickMode::Click);
    packet.slot_changes = Cow::Owned(vec![SlotChange {
        idx: 8,
        stack: ItemStack::EMPTY,
    }]);
    packet.carried_item = boots.clone();
    client.send(&packet);
    tick(&mut app, 2);
    assert_eq!(stack(&app, first, 8), boots);
    let cursor = app.world().get::<CursorItem>(first).unwrap();
    assert!(cursor.0.is_empty());
}

#[test]
fn teams_of_three_pay_their_own_prices() {
    let gameplay = Gameplay::default();
    let price = |size| gameplay.cost("tnt", size).unwrap().amount;
    assert_eq!((price(1), price(2), price(3), price(4)), (4, 4, 8, 8));
    assert_eq!(gameplay.cost("wool", 4).unwrap().amount, 4);
    // Every product has a price.
    for product in &super::PRODUCTS {
        assert!(gameplay.price(product.id).is_some(), "{}", product.id);
    }
}

#[test]
fn an_open_menu_follows_new_prices() {
    let mut app = setup(true);
    let [(first, _client, _), _] = solo(&mut app);
    visit(&mut app, first, false);
    let mut file = app.world().resource::<Gameplay>().clone();
    file.prices.0.get_mut("wool").unwrap().amount = 2;
    app.insert_resource(file);
    app.world_mut().send_event(signals::Reloaded);
    tick(&mut app, 2);
    let lore = format!("{:?}", shown(&app, first, ITEM_SLOTS[0]).nbt);
    assert!(lore.contains("Cost: §f2 Iron"), "{lore}");
}

#[test]
fn every_product_and_upgrade_has_a_short_text() {
    for product in &super::PRODUCTS {
        let lines = super::wrap(super::about(product.id));
        assert!((1..=4).contains(&lines.len()), "{}: {lines:?}", product.id);
        assert!(lines.iter().all(|line| line.len() <= super::LINE));
    }
}
