use std::sync::Arc;

use super::ITEM_SLOTS;
use crate::config::{Cost, Currency, Price, Shop, Store};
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

fn blocks(app: &mut App, entity: Entity, client: &mut MockClientHelper) {
    press(app, entity, client, 1, ClickMode::Click);
}

/// The shop that a player's match has, to change it.
fn shop_of(app: &mut App, entity: Entity) -> Mut<'_, Match> {
    let id = player(app, entity).match_id.unwrap();
    app.world_mut().get_mut::<Match>(id).unwrap()
}

fn cost(amount: i8, currency: Currency) -> Cost {
    let price = Price { currency, amount };
    Cost { price, team: None }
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
        blocks(app, first, client);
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
    blocks(&mut app, first, &mut client);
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

    let mut game = shop_of(&mut app, first);
    Arc::make_mut(&mut game.shop).items[0].costs = vec![cost(4, Currency::Gold)];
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
fn a_bought_sword_replaces_the_wooden_one_and_no_other() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    move_player(&mut app, first, arena::feet(base.shop));
    give(&mut app, first, 9, ItemKind::IronIngot, 10);
    buy(&mut app, first, "stone_sword");
    tick(&mut app, 2);
    let count = |app: &App, sword| {
        let inventory = app.world().get::<Inventory>(first).unwrap();
        items::balance(inventory, sword)
    };
    assert_eq!(item(&app, first, 36), (ItemKind::StoneSword, 1));
    assert_eq!(count(&app, ItemKind::WoodenSword), 0);
    give(&mut app, first, 9, ItemKind::GoldIngot, 7);
    buy(&mut app, first, "iron_sword");
    tick(&mut app, 2);
    assert_eq!(item(&app, first, 36), (ItemKind::StoneSword, 1));
    assert_eq!(count(&app, ItemKind::IronSword), 1);
    assert_eq!(count(&app, ItemKind::WoodenSword), 0);

    // Without any other sword the wooden one is back, and it cannot be thrown away.
    let drop_held = |app: &mut App, client: &mut MockClientHelper, slot: u16| {
        client.send(&UpdateSelectedSlotC2s { slot: slot - 36 });
        client.send(&PlayerActionC2s {
            action: PlayerAction::DropItem,
            position: BlockPos::new(0, 0, 0),
            direction: Direction::Down,
            sequence: VarInt(0),
        });
        tick(app, 3);
    };
    let place = |app: &App, sword| (36..45).find(|&slot| item(app, first, slot).0 == sword);
    drop_held(&mut app, &mut client, 36);
    assert_eq!(count(&app, ItemKind::WoodenSword), 0);
    let iron = place(&app, ItemKind::IronSword).unwrap();
    drop_held(&mut app, &mut client, iron);
    assert_eq!(thrown(&mut app).len(), 2);
    assert_eq!(count(&app, ItemKind::WoodenSword), 1);
    let wooden = place(&app, ItemKind::WoodenSword).unwrap();
    drop_held(&mut app, &mut client, wooden);
    assert_eq!(thrown(&mut app).len(), 2);
    assert_eq!(count(&app, ItemKind::WoodenSword), 1);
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
    let shop = Shop::default();
    let price = |id, size| shop.items[shop.find(id).unwrap()].costs[0].at(size).amount;
    let tnt = |size| price("tnt", size);
    let modes = [Mode::Solo, Mode::Doubles, Mode::Threes, Mode::Fours];
    assert_eq!(modes.map(|mode| tnt(mode.prices())), [4, 4, 8, 8]);
    assert_eq!(price("wool", Mode::Fours.prices()), 4);
    // Every product has a price.
    for product in &shop.items {
        assert!(!product.costs.is_empty(), "{}", product.id);
    }
}

#[test]
fn a_match_keeps_its_shop_and_the_next_one_gets_the_new() {
    let mut app = setup(true);
    let [(first, _client, _), _] = solo(&mut app);
    visit(&mut app, first, false);
    let mut shop = Shop::default();
    shop.items[0].costs = vec![cost(2, Currency::Iron)];
    app.insert_resource(Store(Arc::new(shop)));
    app.world_mut().send_event(signals::Reloaded);
    tick(&mut app, 2);
    let lore = format!("{:?}", shown(&app, first, ITEM_SLOTS[0]).nbt);
    assert!(lore.contains("Cost: §f4 Iron"), "{lore}");
    let next = crate::game::matches::create(app.world_mut(), Mode::Solo);
    let next = app.world().get::<Match>(next).unwrap();
    assert_eq!(next.shop.items[0].costs[0].price.amount, 2);
}

#[test]
fn every_product_and_upgrade_has_a_short_text() {
    let shop = Shop::default();
    let items = shop.items.iter().map(|p| (&p.id, &p.text));
    let upgrades = shop.upgrades.iter().map(|u| (&u.id, &u.text));
    let traps = shop.traps.iter().map(|t| (&t.id, &t.text));
    for (id, text) in items.chain(upgrades).chain(traps) {
        let lines = super::wrap(text);
        assert!((1..=4).contains(&lines.len()), "{id}: {lines:?}");
        assert!(lines.iter().all(|line| line.len() <= super::LINE));
    }
}

/// A shop of a host's own: other tabs, blocks, drinks, upgrades and traps.
#[test]
fn a_shop_of_a_host_works_like_the_included_one() {
    let file = r##"
        quick_buy = ["bricks", "", "ghost"]
        trap_prices = ["1 iron"]
        category = [
            { id = "all", name = "All", icon = "bricks" },
            { id = "more", name = "More", icon = "potion" },
        ]
        [[item]]
        id = "bricks"
        category = "all"
        name = "Strong Bricks"
        gives = "bricks"
        amount = 3
        price = "2 iron"
        [[item]]
        id = "rage"
        category = "more"
        name = "Rage"
        gives = "potion"
        potion = { effect = "strength", level = 2, seconds = 5 }
        price = "1 iron"
        [[upgrade]]
        id = "fast"
        name = "Fast"
        icon = "feather"
        does = "haste"
        levels = [{ price = "1 iron" }, { price = "1 iron" }, { price = "1 iron" }]
        [[trap]]
        id = "slow"
        name = "Slow"
        icon = "string"
        on = "intruder"
        effects = [{ effect = "slowness", level = 3, seconds = 4 }]
    "##;
    let (mut errors, mut warnings) = (Vec::new(), Vec::new());
    let shop = Shop::build(toml::from_str(file).unwrap(), &mut errors, &mut warnings);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(warnings.len(), 1, "{warnings:?}");

    let mut app = setup(true);
    app.insert_resource(Store(Arc::new(shop)));
    let [(first, mut client, _), (second, _, _)] = solo(&mut app);
    record::<crate::game::effects::ApplyEffect>(&mut app);
    record::<signals::TrapTriggered>(&mut app);
    visit(&mut app, first, false);
    assert_eq!(shown(&app, first, 2).item, ItemKind::Potion);
    assert_eq!(shown(&app, first, 3).item, ItemKind::Air);
    assert_eq!(
        shown(&app, first, ITEM_SLOTS[2]).item,
        ItemKind::RedStainedGlassPane
    );
    give(&mut app, first, 9, ItemKind::IronIngot, 64);
    press(
        &mut app,
        first,
        &mut client,
        ITEM_SLOTS[0],
        ClickMode::Click,
    );
    assert_eq!(item(&app, first, 37), (ItemKind::Bricks, 3));
    assert_eq!(
        items::placed_block(ItemKind::Bricks),
        Some(BlockState::BRICKS)
    );
    press(&mut app, first, &mut client, 2, ClickMode::Click);
    press(
        &mut app,
        first,
        &mut client,
        ITEM_SLOTS[0],
        ClickMode::Click,
    );
    assert_eq!(item(&app, first, 38), (ItemKind::Potion, 1));

    visit(&mut app, first, true);
    for _ in 0..3 {
        press(&mut app, first, &mut client, 10, ClickMode::Click);
    }
    press(&mut app, first, &mut client, 28, ClickMode::Click);
    let team = player(&app, first).team.unwrap();
    let owned = round(&app, Mode::Solo).teams[team].upgrades;
    assert_eq!((owned.haste, owned.traps), (3, [Some(0), None, None]));
    // The queue has one place here.
    press(&mut app, first, &mut client, 28, ClickMode::Click);
    assert_eq!(
        item(&app, first, 9),
        (ItemKind::IronIngot, 64 - 2 - 1 - 3 - 1)
    );

    let bed = round(&app, Mode::Solo).base(team).bed.foot;
    move_player(&mut app, second, arena::feet(bed) + DVec3::Y);
    tick(&mut app, 3);
    assert_eq!(recorded::<signals::TrapTriggered>(&app)[0].trap, "Slow");
    let slowed = recorded::<crate::game::effects::ApplyEffect>(&app)
        .iter()
        .any(|apply| apply.player == second && (apply.level, apply.ticks) == (3, 80));
    assert!(slowed);
}
