use crate::game::support::*;

#[test]
fn a_sneaking_player_can_bridge_from_an_edge() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    give(&mut app, first, 36, base.wool().0, 16);
    let [x, _, z] = base.spawn.map(|value| value.floor() as i32);
    let edge = BlockPos::new(x + 8, 64, z);
    let bridge = edge.get_in_direction(Direction::East);
    assert_eq!(block(&app, bridge), BlockState::AIR);
    // The center of the player hangs over the edge.
    move_player(
        &mut app,
        first,
        arena::feet(edge) + DVec3::new(0.75, 1.0, 0.0),
    );
    place(&mut client, Hand::Main, edge, Direction::East);
    app.update();
    assert_eq!(block(&app, bridge), base.wool().1);
    assert_eq!(item(&app, first, 36).1, 15);
}

#[test]
fn a_refused_block_returns_to_the_stack() {
    let mut app = setup(true);
    let [(first, mut client, base), (second, _, _)] = solo(&mut app);
    give(&mut app, first, 36, base.wool().0, 16);
    let [x, _, z] = base.spawn.map(|value| value.floor() as i32);
    let floor = BlockPos::new(x + 2, 64, z);
    let above = floor.get_in_direction(Direction::Up);
    move_player(&mut app, first, arena::feet(above));
    app.update();
    client.collect_received();
    client.clear_received();

    place(&mut client, Hand::Main, floor, Direction::Up);
    app.update();
    assert_eq!(block(&app, above), BlockState::AIR);
    let (blocks, slots) = corrections(&mut client);
    assert!(blocks.contains(&above));
    assert_eq!(slots, [(36, 16)]);

    // Another player is in the way.
    move_player(&mut app, first, arena::feet(above) + DVec3::X * 2.0);
    move_player(&mut app, second, arena::feet(above) + DVec3::X * 0.7);
    place(&mut client, Hand::Main, floor, Direction::Up);
    app.update();
    assert_eq!(block(&app, above), BlockState::AIR);
    assert_eq!(corrections(&mut client).1, [(36, 16)]);

    move_player(&mut app, second, arena::feet(above) + DVec3::X * 0.81);
    place(&mut client, Hand::Main, floor, Direction::Up);
    // Scrolling right after placing must not change which stack was used.
    client.send(&UpdateSelectedSlotC2s { slot: 1 });
    app.update();
    assert_eq!(block(&app, above), base.wool().1);
    assert_eq!(item(&app, first, 36).1, 15);
}

#[test]
fn any_wool_can_be_placed_from_either_hand() {
    let mut app = setup(true);
    let [(first, mut client, base), (_, _, enemy)] = solo(&mut app);
    give(&mut app, first, 45, enemy.wool().0, 2);
    let [x, _, z] = base.spawn.map(|value| value.floor() as i32);
    let floor = BlockPos::new(x + 2, 64, z);
    place(&mut client, Hand::Off, floor, Direction::Up);
    app.update();
    let placed = floor.get_in_direction(Direction::Up);
    assert_eq!(block(&app, placed), enemy.wool().1);
    assert_eq!(item(&app, first, 45).1, 1);
}

#[test]
fn blocks_break_as_fast_as_the_client_breaks_them() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    let [x, _, z] = base.spawn.map(|value| value.floor() as i32);
    let floor = BlockPos::new(x + 2, 64, z);
    let clay = floor.get_in_direction(Direction::Up);
    give(&mut app, first, 36, ItemKind::Terracotta, 1);
    place(&mut client, Hand::Main, floor, Direction::Up);
    app.update();
    assert_eq!(block(&app, clay), BlockState::TERRACOTTA);

    // Only the top is visible past this block.
    let cover = clay.get_in_direction(Direction::West);
    set_block(&mut app, Mode::Solo, cover, BlockState::BLUE_WOOL);
    move_player(&mut app, first, arena::feet(clay) - DVec3::X * 2.0);
    give(&mut app, first, 36, ItemKind::DiamondPickaxe, 1);
    dig_block(&mut app, &mut client, clay);
    assert_eq!(block(&app, clay), BlockState::AIR);

    let [foot, head] = base.bed_blocks();
    move_player(&mut app, first, arena::feet(foot) + DVec3::Z);
    app.update();
    corrections(&mut client);
    dig_block(&mut app, &mut client, foot);
    let (blocks, _) = corrections(&mut client);
    assert!(blocks.contains(&foot) && blocks.contains(&head));
}
