use crate::game::physics;
use crate::game::support::*;

#[test]
fn closing_a_window_returns_loose_items() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    let wool = base.wool().0;
    give(&mut app, first, 40, wool, 60);
    give(&mut app, first, 2, wool, 10);
    app.world_mut().get_mut::<CursorItem>(first).unwrap().0 =
        ItemStack::new(ItemKind::Obsidian, 3, None);
    client.send(&CloseHandledScreenC2s { window_id: 0 });
    app.update();
    assert_eq!(item(&app, first, 2).1.max(0), 0);
    assert_eq!(item(&app, first, 40), (wool, 64));
    let total: i32 = (9..45)
        .map(|slot| item(&app, first, slot))
        .filter(|(kind, _)| *kind == wool)
        .map(|(_, count)| i32::from(count))
        .sum();
    assert_eq!(total, 70);
    assert!((9..45).any(|slot| item(&app, first, slot) == (ItemKind::Obsidian, 3)));
    assert!(app.world().get::<CursorItem>(first).unwrap().0.is_empty());

    // Without room, the item lies on the ground instead.
    for slot in 9..45 {
        give(&mut app, first, slot, ItemKind::OakPlanks, 64);
    }
    app.world_mut().get_mut::<CursorItem>(first).unwrap().0 =
        ItemStack::new(ItemKind::Obsidian, 3, None);
    client.send(&CloseHandledScreenC2s { window_id: 0 });
    app.update();
    let drops = thrown(&mut app);
    assert_eq!(drops.len(), 1);
    assert_eq!((drops[0].1, drops[0].2), (ItemKind::Obsidian, 3));
}

#[test]
fn thrown_items_land_ahead_and_the_shield_comes_back() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    give(&mut app, first, 36, base.wool().0, 5);
    app.update();
    corrections(&mut client);
    let drop = |action| PlayerActionC2s {
        action,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(0),
    };
    client.send(&drop(PlayerAction::DropItem));
    app.update();
    // Clients until 1.12 wait for the new count.
    let frames = client.collect_received();
    assert_eq!(frames.first::<InventoryS2c>().slots[36].count, 4);
    // It flies and slides for a while.
    tick(&mut app, 30);
    let drops = thrown(&mut app);
    assert_eq!((drops[0].1, drops[0].2), (base.wool().0, 1));
    let position = app.world().get::<Position>(first).unwrap().0;
    assert!(drops[0].0.distance(position) > 1.9);

    // It stays there while its owner stands still, and can be fetched.
    tick(&mut app, 60);
    assert_eq!(item(&app, first, 36).1, 4);
    move_player(&mut app, first, drops[0].0);
    app.update();
    assert_eq!(item(&app, first, 36).1, 5);
    app.update();
    assert!(thrown(&mut app).is_empty());

    client.send(&click(&app, first, 45, 1, ClickMode::DropKey));
    app.update();
    assert_eq!(item(&app, first, 45), (ItemKind::Shield, 1));
    assert!(thrown(&mut app).is_empty());
}

#[test]
fn a_right_click_outside_the_window_drops_one_item() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    app.world_mut().get_mut::<CursorItem>(first).unwrap().0 =
        ItemStack::new(ItemKind::Obsidian, 3, None);
    let mut packet = click(&app, first, -999, 1, ClickMode::Click);
    packet.carried_item = ItemStack::new(ItemKind::Obsidian, 2, None);
    client.send(&packet);
    app.update();
    assert_eq!(app.world().get::<CursorItem>(first).unwrap().0.count, 2);
    assert_eq!(thrown(&mut app)[0].2, 1);
}

fn toss(app: &mut App, position: DVec3, velocity: DVec3, stack: ItemStack) {
    let id = match_of(app, Mode::Solo);
    let world = app.world_mut();
    drops::toss(&mut world.commands(), id, position, velocity, stack, 40);
    world.flush();
}

fn loose(app: &mut App) -> Vec<(drops::Loose, i8)> {
    let mut query = app
        .world_mut()
        .query_filtered::<(&drops::Drop, &drops::Loose, &valence::entity::item::Stack), Without<Despawned>>();
    query
        .iter(app.world())
        .filter(|(drop, _, _)| drop.site.is_none())
        .map(|(_, loose, stack)| (*loose, stack.0.count))
        .collect()
}

#[test]
fn items_fall_slide_stop_at_walls_and_join() {
    let mut app = setup(true);
    let _players = solo(&mut app);
    let wall = BlockPos::new(2, 65, 9);
    set_block(&mut app, Mode::Solo, wall, BlockState::STONE);
    let stack = |count| ItemStack::new(ItemKind::Obsidian, count, None);
    let start = DVec3::new(0.5, 65.5, 9.5);
    toss(&mut app, start, DVec3::X * 0.8, stack(3));
    toss(&mut app, start, DVec3::X * 0.8, stack(4));
    // Over the edge of the world.
    toss(
        &mut app,
        DVec3::new(500.5, 60.0, 0.5),
        DVec3::ZERO,
        stack(1),
    );
    tick(&mut app, 60);
    let lying = loose(&mut app);
    assert_eq!(lying.len(), 1, "joined, and the one in the void is gone");
    let (lying, count) = lying[0];
    assert_eq!(count, 7);
    assert!(lying.resting);
    assert!((lying.position.y - 65.0).abs() < 1e-6, "{}", lying.position);
    assert!(lying.position.x < 2.0 && lying.position.x > 0.5);

    // It falls again when what it lies on is gone.
    let below = physics::cell(lying.position - DVec3::Y * 0.5);
    set_block(&mut app, Mode::Solo, below, BlockState::AIR);
    tick(&mut app, 15);
    assert!(loose(&mut app)
        .first()
        .is_none_or(|(l, _)| l.position.y < 65.0));
}

#[test]
fn teammates_at_a_generator_each_get_what_one_picks_up() {
    let mut app = setup(true);
    let players = ["A", "B", "C", "D"].map(|name| connect(&mut app, name));
    let mut players = players.map(|(entity, mut client)| {
        queue(&mut client, Mode::FourVsFour);
        (entity, client)
    });
    tick(&mut app, START_DELAY + 42);
    let team = |app: &App, entity| player(app, entity).team.unwrap();
    let first = players[0].0;
    let mate = players[1..]
        .iter()
        .map(|p| p.0)
        .find(|&p| team(&app, p) == team(&app, first));
    let mate = mate.expect("two on a team");
    let at = DVec3::new(0.5, 65.0, 9.5);
    for (index, (entity, _)) in players.iter_mut().enumerate() {
        let away = DVec3::new(20.0 + index as f64 * 3.0, 100.0, 0.5);
        move_player(&mut app, *entity, away);
    }
    move_player(&mut app, first, at);
    move_player(&mut app, mate, at);
    let id = match_of(&app, Mode::FourVsFour);
    let ready = app.world().resource::<Server>().current_tick() + 10;
    let world = app.world_mut();
    let iron = ItemStack::new(ItemKind::IronIngot, 5, None);
    let site = BlockPos::new(0, 65, 9);
    drops::generate(&mut world.commands(), id, site, at, iron, ready);
    world.flush();
    let count = |app: &App, entity| {
        let inventory = app.world().get::<Inventory>(entity).unwrap();
        crate::game::items::balance(inventory, ItemKind::IronIngot)
    };
    // It lies there for a moment first.
    tick(&mut app, 8);
    assert_eq!((count(&app, first), count(&app, mate)), (0, 0));
    tick(&mut app, 4);
    assert_eq!((count(&app, first), count(&app, mate)), (5, 5));
}

#[test]
fn what_a_click_put_on_the_cursor_survives_a_drop_in_the_same_tick() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    give(&mut app, first, 20, ItemKind::Diamond, 10);
    app.world_mut().get_mut::<CursorItem>(first).unwrap().0 =
        ItemStack::new(ItemKind::Obsidian, 3, None);
    app.update();
    let mut drop = click(&app, first, -999, 1, ClickMode::Click);
    drop.carried_item = ItemStack::new(ItemKind::Obsidian, 2, None);
    client.send(&drop);
    let mut take = click(&app, first, 20, 0, ClickMode::Click);
    take.slot_changes = Cow::Owned(vec![SlotChange {
        idx: 20,
        stack: ItemStack::EMPTY,
    }]);
    take.carried_item = ItemStack::new(ItemKind::Diamond, 10, None);
    client.send(&take);
    app.update();
    let cursor = app.world().get::<CursorItem>(first).unwrap().0.clone();
    assert_eq!((cursor.item, cursor.count), (ItemKind::Diamond, 10));
    let obsidian: i8 = thrown(&mut app).iter().map(|drop| drop.2).sum();
    assert_eq!(obsidian, 3);
}

#[test]
fn the_offhand_key_and_clicks_change_nothing() {
    use valence::protocol::packets::play::click_slot_c2s::{ClickMode, SlotChange};
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    give(&mut app, first, 37, ItemKind::RedWool, 7);
    client.send(&UpdateSelectedSlotC2s { slot: 1 });
    app.update();
    let kept = |app: &App| {
        assert_eq!(item(app, first, 45), (ItemKind::Shield, 1));
        assert_eq!(item(app, first, 37), (ItemKind::RedWool, 7));
    };
    client.send(&PlayerActionC2s {
        action: PlayerAction::SwapItemWithOffhand,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(0),
    });
    hush([&mut client]);
    app.update();
    kept(&app);
    // The client is told, whatever it has shown.
    let frames = client.collect_received().0;
    let whole = frames.iter().rfind(|frame| frame.id == InventoryS2c::ID);
    let whole = whole.expect("the inventory is sent again");
    let whole = whole.decode::<InventoryS2c>().unwrap();
    assert_eq!(whole.slots[37].item, ItemKind::RedWool);
    assert_eq!(whole.slots[45].item, ItemKind::Shield);
    // The same with the key over a slot of the inventory.
    let mut swap = click(&app, first, 37, 40, ClickMode::Hotbar);
    let changes = [(37, ItemKind::Shield, 1), (45, ItemKind::RedWool, 7)];
    let changes = changes.map(|(idx, kind, count)| SlotChange {
        idx,
        stack: ItemStack::new(kind, count, None),
    });
    swap.slot_changes = changes.to_vec().into();
    client.send(&swap);
    app.update();
    kept(&app);
}
