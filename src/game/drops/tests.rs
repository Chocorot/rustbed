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
