use crate::game::support::*;

#[test]
fn players_hear_what_happens_but_nothing_twice() {
    let mut app = setup(true);
    let [(first, mut client, base), (second, mut other, enemy)] = solo(&mut app);
    // Away from the forges.
    let floor = BlockPos::new(0, 64, 6);
    let wool = floor.get_in_direction(Direction::Up);
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 9.5));
    move_player(&mut app, second, DVec3::new(2.5, 65.0, 9.5));
    give(&mut app, first, 36, base.wool().0, 1);
    tick(&mut app, 2);
    heard(&mut client);
    heard(&mut other);

    place(&mut client, Hand::Main, floor, Direction::Up);
    app.update();
    assert_eq!(heard(&mut client), [""; 0]);
    assert_eq!(heard(&mut other), ["block.wool.place"]);

    stand(&mut app);
    client.send(&PlayerActionC2s {
        action: PlayerAction::StartDestroyBlock,
        position: wool,
        direction: Direction::Up,
        sequence: VarInt(2),
    });
    tick(&mut app, 20);
    client.send(&PlayerActionC2s {
        action: PlayerAction::StopDestroyBlock,
        position: wool,
        direction: Direction::Up,
        sequence: VarInt(3),
    });
    app.update();
    assert_eq!(heard(&mut client), [""; 0]);
    assert_eq!(heard(&mut other), ["event 2001"]);

    let target = app.world().get::<EntityId>(second).unwrap().get();
    move_player(&mut app, second, DVec3::new(1.5, 65.0, 9.5));
    attack(&mut client, target);
    app.update();
    assert_eq!(heard(&mut client), ["entity.player.hurt"]);
    assert_eq!(heard(&mut other), [""; 0]);

    move_player(&mut app, first, arena::feet(enemy.bed.foot) + DVec3::Z);
    dig_block(&mut app, &mut client, enemy.bed.foot);
    assert_eq!(heard(&mut client), ["entity.ender_dragon.growl"]);
    // The team that lost it hears something worse.
    assert_eq!(heard(&mut other), ["event 2001", "entity.wither.spawn"]);

    move_player(&mut app, first, arena::feet(base.shop));
    command(&mut client, "buy wool");
    app.update();
    give(&mut app, first, 9, ItemKind::IronIngot, 4);
    command(&mut client, "buy wool");
    app.update();
    let sounds = ["entity.villager.no", "block.note_block.pling"];
    assert_eq!(heard(&mut client), sounds);

    // From the menu it sounds the same: not of a click as well.
    visit(&mut app, first, &mut client, false);
    give(&mut app, first, 9, ItemKind::IronIngot, 4);
    heard(&mut client);
    let wool = crate::game::shop::ITEM_SLOTS[0] as i16;
    client.send(&click(&app, first, wool, 0, ClickMode::Click));
    tick(&mut app, 2);
    assert_eq!(heard(&mut client), ["block.note_block.pling"]);
    app.world_mut().entity_mut(first).remove::<OpenInventory>();

    let drop = PlayerActionC2s {
        action: PlayerAction::DropAllItems,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(0),
    };
    give(&mut app, first, 36, ItemKind::Obsidian, 3);
    client.send(&drop);
    // It flies before it lies.
    tick(&mut app, 45);
    let lying = thrown(&mut app);
    let landed = lying
        .iter()
        .find(|(_, kind, _)| *kind == ItemKind::Obsidian);
    let landed = landed.expect("the item is on the ground").0;
    heard(&mut client);
    heard(&mut other);
    move_player(&mut app, first, landed);
    app.update();
    assert!(heard(&mut client).contains(&"pickup x3 own true".to_owned()));
    assert!(heard(&mut other).contains(&"pickup x3 own false".to_owned()));
}

#[test]
fn a_match_starts_and_ends_with_a_sound() {
    let mut app = setup(true);
    leaving_is_final(&mut app);
    let players = ["First", "Second"].map(|name| connect(&mut app, name));
    let [(_, mut first), (_, mut second)] = players;
    queue(&mut first, Mode::Solo);
    queue(&mut second, Mode::Solo);
    tick(&mut app, START_DELAY + 3);
    let mut expected = vec!["block.note_block.hat"; 5];
    expected.push("entity.player.levelup");
    assert_eq!(heard(&mut first), expected);
    assert_eq!(heard(&mut second), expected);

    command(&mut second, "lobby");
    tick(&mut app, 3);
    // The end of the match, and the new level that winning it brought.
    assert_eq!(heard(&mut first), ["entity.player.levelup"; 2]);
    // Only their own way back to the lobby.
    assert_eq!(heard(&mut second), ["entity.enderman.teleport"]);
}

#[test]
fn others_hear_a_throw() {
    let mut app = setup(true);
    let [(first, mut client, _), (_, mut other, _)] = solo(&mut app);
    give(&mut app, first, 37, ItemKind::EnderPearl, 1);
    client.send(&UpdateSelectedSlotC2s { slot: 1 });
    tick(&mut app, 2);
    heard(&mut other);
    client.send(&PlayerInteractItemC2s {
        hand: Hand::Main,
        sequence: VarInt(1),
    });
    tick(&mut app, 2);
    let sounds = heard(&mut other);
    let throw = "entity.ender_pearl.throw";
    assert!(sounds.iter().any(|s| s.contains(throw)), "{sounds:?}");
}
