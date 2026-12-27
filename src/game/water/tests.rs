use crate::game::support::*;

/// A stone floor of `half` blocks to each side, high above the first base, and
/// the block over its middle. The player stands at its edge.
fn floor(app: &mut App, half: i32) -> (Entity, MockClientHelper, BlockPos) {
    let [(first, client, base), _] = solo(app);
    let middle = BlockPos::new(base.forge.x, base.forge.y + 12, base.forge.z);
    for x in -half..=half {
        for z in -half..=half {
            let pos = BlockPos::new(middle.x + x, middle.y, middle.z + z);
            set_block(app, Mode::Solo, pos, BlockState::STONE);
        }
    }
    let above = middle.get_in_direction(Direction::Up);
    move_player(app, first, arena::feet(above) + DVec3::new(0.0, 0.0, 2.0));
    (first, client, above)
}

fn pour(app: &mut App, first: Entity, client: &mut MockClientHelper, pos: BlockPos) {
    give(app, first, 36, ItemKind::WaterBucket, 1);
    place(
        client,
        Hand::Main,
        pos.get_in_direction(Direction::Down),
        Direction::Up,
    );
    tick(app, 2);
    assert!(stack(app, first, 36).item != ItemKind::WaterBucket);
}

/// The level of the water at a place, seen from `middle`.
fn level(app: &App, middle: BlockPos, [x, y, z]: [i32; 3]) -> Option<u8> {
    let state = block(app, BlockPos::new(middle.x + x, middle.y + y, middle.z + z));
    (0..=8).find(|level| super::water(*level) == state)
}

#[test]
fn water_spreads_seven_blocks_and_stays() {
    let mut app = setup(true);
    let (first, mut client, middle) = floor(&mut app, 12);
    pour(&mut app, first, &mut client, middle);
    assert_eq!(level(&app, middle, [0, 0, 0]), Some(0));
    tick(&mut app, 7 * super::STEP + 6);
    for (at, expected) in [
        ([1, 0, 0], Some(1)),
        ([0, 0, -7], Some(7)),
        ([4, 0, 3], Some(7)),
        ([8, 0, 0], None),
        ([4, 0, 4], None),
    ] {
        assert_eq!(level(&app, middle, at), expected, "{at:?}");
    }
    tick(&mut app, 400);
    assert_eq!(level(&app, middle, [7, 0, 0]), Some(7));

    // A block on the source drains it all.
    move_player(
        &mut app,
        first,
        arena::feet(middle) + DVec3::new(0.0, 0.0, 2.0),
    );
    give(&mut app, first, 36, ItemKind::Obsidian, 1);
    let under = middle.get_in_direction(Direction::Down);
    place(&mut client, Hand::Main, under, Direction::Up);
    tick(&mut app, 2);
    assert_eq!(block(&app, middle), BlockState::OBSIDIAN);
    tick(&mut app, 100);
    assert_eq!(level(&app, middle, [1, 0, 0]), None);
    assert_eq!(level(&app, middle, [7, 0, 0]), None);
}

#[test]
fn water_runs_to_the_nearest_edge_and_falls() {
    let mut app = setup(true);
    let (first, mut client, middle) = floor(&mut app, 12);
    // A hole two blocks to the east.
    let hole = BlockPos::new(middle.x + 2, middle.y - 1, middle.z);
    set_block(&mut app, Mode::Solo, hole, BlockState::AIR);
    pour(&mut app, first, &mut client, middle);
    tick(&mut app, 60);
    assert_eq!(level(&app, middle, [1, 0, 0]), Some(1));
    assert_eq!(level(&app, middle, [2, 0, 0]), Some(2));
    assert_eq!(level(&app, middle, [-1, 0, 0]), None);
    assert_eq!(level(&app, middle, [0, 0, 1]), None);
    for down in 1..5 {
        assert_eq!(level(&app, middle, [2, -down, 0]), Some(8), "{down}");
    }
}

#[test]
fn a_sponge_takes_water_and_a_limit_dries_it() {
    let mut app = setup(true);
    let (first, mut client, middle) = floor(&mut app, 12);
    pour(&mut app, first, &mut client, middle);
    tick(&mut app, 60);
    give(&mut app, first, 36, ItemKind::Sponge, 1);
    let under = BlockPos::new(middle.x + 1, middle.y - 1, middle.z);
    place(&mut client, Hand::Main, under, Direction::Up);
    tick(&mut app, 80);
    assert_eq!(level(&app, middle, [0, 0, 0]), None);
    assert_eq!(level(&app, middle, [-7, 0, 0]), None);

    app.world_mut()
        .resource_mut::<crate::config::Gameplay>()
        .items
        .water_ticks = 60;
    pour(&mut app, first, &mut client, middle);
    tick(&mut app, 40);
    assert_eq!(level(&app, middle, [0, 0, 0]), Some(0));
    tick(&mut app, 80);
    assert_eq!(level(&app, middle, [0, 0, 0]), None);
    assert_eq!(level(&app, middle, [-2, 0, 0]), None);
}

#[test]
fn water_stays_out_of_protected_places_and_shields_blocks() {
    let mut app = setup(true);
    let (first, mut client, middle) = floor(&mut app, 12);
    let id = match_of(&app, Mode::Solo);
    let game = app.world().get::<Match>(id).unwrap();
    let protected = game.map.bases[player(&app, first).team.unwrap()].forge;
    assert!(crate::game::blocks::is_protected(game, protected));
    // Next to the forge, on its own floor.
    let start = (1..12)
        .map(|x| BlockPos::new(protected.x + x, protected.y, protected.z))
        .find(|pos| !crate::game::blocks::is_protected(game, *pos))
        .unwrap();
    for x in -12..=0 {
        let pos = BlockPos::new(start.x + x, start.y - 1, start.z);
        set_block(&mut app, Mode::Solo, pos, BlockState::STONE);
        let pos = BlockPos::new(start.x + x, start.y, start.z);
        set_block(&mut app, Mode::Solo, pos, BlockState::AIR);
    }
    move_player(&mut app, first, arena::feet(start));
    pour(&mut app, first, &mut client, start);
    tick(&mut app, 60);
    assert!(level(&app, start, [0, 0, 0]).is_some());
    let west = start.get_in_direction(Direction::West);
    assert_eq!(block(&app, west), BlockState::AIR);

    // Placed wool in the water outlives an explosion there.
    move_player(
        &mut app,
        first,
        arena::feet(middle) + DVec3::new(0.0, 0.0, 2.0),
    );
    pour(&mut app, first, &mut client, middle);
    tick(&mut app, 60);
    let wool = BlockPos::new(middle.x + 2, middle.y, middle.z);
    set_block(&mut app, Mode::Solo, wool, BlockState::WHITE_WOOL);
    let mut game = app.world_mut().get_mut::<Match>(id).unwrap();
    game.placed.insert(wool);
    let blast = crate::game::explosions::Blast {
        id,
        owner: None,
        team: None,
        position: arena::center(BlockPos::new(middle.x + 1, middle.y, middle.z)),
        item: ItemKind::Tnt,
    };
    let mut blasts = app
        .world_mut()
        .resource_mut::<crate::game::explosions::Blasts>();
    blasts.0.push_back(blast);
    tick(&mut app, 2);
    assert_eq!(block(&app, wool), BlockState::WHITE_WOOL);
}
