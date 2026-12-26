use crate::game::items;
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
    // The offhand is the shield's, so the rest is with the other items.
    let inventory = app.world().get::<Inventory>(first).unwrap();
    assert_eq!(items::balance(inventory, enemy.wool().0), 1);
    assert_eq!(item(&app, first, 45), (ItemKind::Shield, 1));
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

#[test]
fn a_spawn_cannot_be_built_in() {
    let mut app = setup(true);
    let [(first, mut client, _), (_, _, enemy)] = solo(&mut app);
    let feet = DVec3::from(enemy.spawn);
    move_player(&mut app, first, feet + DVec3::new(2.0, 0.0, 0.0));
    give(&mut app, first, 36, ItemKind::Obsidian, 5);
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    app.update();
    let floor = BlockPos::from(feet - DVec3::Y);
    // The other player still stands there, so move them out of the way.
    let second = round(&app, Mode::Solo).roster.iter().copied();
    let second = second.into_iter().find(|&p| p != first).unwrap();
    move_player(&mut app, second, DVec3::new(0.5, 65.0, 9.5));
    app.update();
    place(&mut client, Hand::Main, floor, Direction::Up);
    app.update();
    assert!(block(&app, floor.get_in_direction(Direction::Up)).is_air());
    assert_eq!(item(&app, first, 36).1, 5);
}

#[test]
fn the_water_of_a_map_comes_back_when_a_block_in_it_is_broken() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    let floor = BlockPos::new(0, 64, 11);
    let pos = floor.get_in_direction(Direction::Up);
    let id = match_of(&app, Mode::Solo);
    let mut game = app.world_mut().get_mut::<Match>(id).unwrap();
    let mut map = (*game.map).clone();
    map.blocks.set(pos, BlockState::WATER);
    game.map = std::sync::Arc::new(map);
    set_block(&mut app, Mode::Solo, pos, BlockState::WATER);
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 9.5));
    give(&mut app, first, 36, base.wool().0, 5);
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    app.update();
    place(&mut client, Hand::Main, floor, Direction::Up);
    app.update();
    assert_eq!(block(&app, pos), base.wool().1);
    stand(&mut app);
    client.send(&PlayerActionC2s {
        action: PlayerAction::StartDestroyBlock,
        position: pos,
        direction: Direction::Up,
        sequence: VarInt(2),
    });
    tick(&mut app, 60);
    client.send(&PlayerActionC2s {
        action: PlayerAction::StopDestroyBlock,
        position: pos,
        direction: Direction::Up,
        sequence: VarInt(3),
    });
    tick(&mut app, 2);
    assert_eq!(block(&app, pos), BlockState::WATER);
}

#[test]
fn a_broken_block_pops_out_and_can_be_picked_up() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 2.5));
    let wool = BlockPos::new(0, 65, 5);
    let id = match_of(&app, Mode::Solo);
    set_block(&mut app, Mode::Solo, wool, BlockState::RED_WOOL);
    let mut game = app.world_mut().get_mut::<Match>(id).unwrap();
    game.placed.insert(wool);
    give(&mut app, first, 36, ItemKind::Shears, 1);
    client.send(&PlayerActionC2s {
        action: PlayerAction::StartDestroyBlock,
        position: wool,
        direction: Direction::Up,
        sequence: VarInt(2),
    });
    tick(&mut app, 30);
    client.send(&PlayerActionC2s {
        action: PlayerAction::StopDestroyBlock,
        position: wool,
        direction: Direction::Up,
        sequence: VarInt(3),
    });
    tick(&mut app, 2);
    assert!(block(&app, wool).is_air());
    let lying = thrown(&mut app);
    assert_eq!(lying.len(), 1);
    assert_eq!((lying[0].1, lying[0].2), (ItemKind::RedWool, 1));
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 5.5));
    tick(&mut app, 12);
    assert!(thrown(&mut app).is_empty());
    let inventory = app.world().get::<Inventory>(first).unwrap();
    assert_eq!(items::balance(inventory, ItemKind::RedWool), 1);
}
