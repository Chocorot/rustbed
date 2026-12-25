use crate::game::items;
use crate::game::support::*;

#[test]
fn a_tower_rises_with_a_door_and_a_ladder() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    // Away from the island, on a block of its own.
    let ground = BlockPos::new(base.forge.x, base.forge.y + 8, base.forge.z);
    set_block(&mut app, Mode::Solo, ground, BlockState::STONE);
    let door = ground.get_in_direction(Direction::Up);
    move_player(
        &mut app,
        first,
        arena::feet(door) + DVec3::new(0.0, 0.0, -2.0),
    );
    let tower = items::tagged(ItemKind::Chest, 1, "tower");
    app.world_mut()
        .get_mut::<Inventory>(first)
        .unwrap()
        .set_slot(36, tower);
    place(&mut client, Hand::Main, ground, Direction::Up);
    tick(&mut app, 40);
    assert!(stack(&app, first, 36).item != ItemKind::Chest);
    let wool = base_of(Mode::Solo, player(&app, first).team.unwrap())
        .wool()
        .1;
    // The player looks south, towards positive z.
    let at =
        |x: i32, y: i32, z: i32| block(&app, BlockPos::new(door.x + x, door.y + y, door.z + z));
    assert_eq!(at(0, 0, 0), BlockState::AIR);
    assert_eq!(at(1, 0, 0), wool);
    assert_eq!(at(0, 2, 0), wool);
    assert_eq!(at(0, 0, 4), wool);
    for y in 0..5 {
        assert_eq!(at(0, y, 3).to_kind(), BlockKind::Ladder, "ladder at {y}");
    }
    assert_eq!(at(1, 4, 1), wool);
}
