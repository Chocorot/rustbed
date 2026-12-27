use std::collections::BTreeSet;

use super::{plan, BLOCKS_PER_TICK};
use crate::game::items;
use crate::game::support::*;

/// Each height from above, with the player below, looking up the page. `#` is
/// wool and `H` the ladder.
const SHAPE: [(std::ops::RangeInclusive<i32>, [&str; 6]); 5] = [
    (
        0..=2,
        [
            ".......", "..###..", ".#.H.#.", ".#...#.", "..#.#..", ".......",
        ],
    ),
    (
        3..=4,
        [
            ".......", "..###..", ".#.H.#.", ".#...#.", "..###..", ".......",
        ],
    ),
    (
        5..=5,
        [
            ".#.#.#.", "#######", ".##H##.", ".#####.", "#######", ".#.#.#.",
        ],
    ),
    (
        6..=6,
        [
            ".#####.", "#.....#", "#.....#", "#.....#", "#.....#", ".#####.",
        ],
    ),
    (
        7..=7,
        [
            ".#.#.#.", "#.....#", ".......", ".......", "#.....#", ".#.#.#.",
        ],
    ),
];

#[test]
fn a_tower_has_the_known_shape_in_every_direction() {
    let foot = BlockPos::new(10, 70, -20);
    let wool = BlockState::RED_WOOL;
    // Where a step ahead and one to the right lead.
    for (forward, ahead, right, facing) in [
        (Direction::North, [0, -1], [1, 0], PropValue::South),
        (Direction::East, [1, 0], [0, 1], PropValue::West),
        (Direction::South, [0, 1], [-1, 0], PropValue::North),
        (Direction::West, [-1, 0], [0, -1], PropValue::East),
    ] {
        let mut expected = BTreeSet::new();
        for (heights, rows) in SHAPE {
            for (row, line) in (0..).zip(rows) {
                for (column, mark) in (0..).zip(line.chars()) {
                    let (depth, across) = (2 - row, column - 3);
                    let x = foot.x + ahead[0] * depth + right[0] * across;
                    let z = foot.z + ahead[1] * depth + right[1] * across;
                    let block = match mark {
                        '#' => wool,
                        'H' => BlockState::LADDER.set(PropName::Facing, facing),
                        _ => continue,
                    };
                    for up in heights.clone() {
                        expected.insert(([x, foot.y + up, z], block.to_raw()));
                    }
                }
            }
        }
        let plan = plan(foot, forward, wool);
        let built: BTreeSet<_> = plan
            .iter()
            .map(|(pos, block)| ([pos.x, pos.y, pos.z], block.to_raw()))
            .collect();
        assert_eq!(built, expected, "{forward:?}");
        assert_eq!(built.len(), plan.len(), "nothing twice");
    }
}

#[test]
fn a_tower_pops_up_around_its_ladder() {
    let mut app = setup(true);
    let [(first, mut client, base), (_, mut other, _)] = solo(&mut app);
    // Away from the island, on a block of its own.
    let ground = BlockPos::new(base.forge.x, base.forge.y + 8, base.forge.z);
    set_block(&mut app, Mode::Solo, ground, BlockState::STONE);
    let foot = ground.get_in_direction(Direction::Up);
    let feet = arena::feet(foot) + DVec3::new(0.0, 0.0, -2.0);
    move_player(&mut app, first, feet);
    let tower = items::tagged(ItemKind::Chest, 1, "tower");
    app.world_mut()
        .get_mut::<Inventory>(first)
        .unwrap()
        .set_slot(36, tower);
    heard(&mut client);
    place(&mut client, Hand::Main, ground, Direction::Up);
    tick(&mut app, 20);
    assert!(stack(&app, first, 36).item != ItemKind::Chest);
    let pop = |sounds: Vec<String>| sounds.iter().any(|sound| sound.contains("chicken.egg"));
    assert!(pop(heard(&mut client)), "the builder hears it");
    assert!(pop(heard(&mut other)));
    let wool = base_of(Mode::Solo, player(&app, first).team.unwrap())
        .wool()
        .1;
    // The player looks south, towards positive z.
    let at = |app: &App, x: i32, y: i32, z: i32| {
        block(app, BlockPos::new(foot.x + x, foot.y + y, foot.z + z))
    };
    tick(&mut app, 130 / BLOCKS_PER_TICK as i64);
    for y in 0..=5 {
        assert_eq!(at(&app, 0, y, 0).to_kind(), BlockKind::Ladder, "{y}");
    }
    for y in 0..3 {
        assert_eq!(at(&app, 0, y, -2), BlockState::AIR, "the door at {y}");
    }
    assert_eq!(at(&app, 0, 3, -2), wool);
    assert_eq!(at(&app, 1, 0, -2), wool);
    assert_eq!(at(&app, 0, 0, 1), wool);
}

#[test]
fn a_place_with_a_player_in_it_is_built_when_they_are_gone() {
    let mut app = setup(true);
    let [(first, mut client, base), (second, _other, _)] = solo(&mut app);
    let ground = BlockPos::new(base.forge.x, base.forge.y + 8, base.forge.z);
    set_block(&mut app, Mode::Solo, ground, BlockState::STONE);
    let foot = ground.get_in_direction(Direction::Up);
    let feet = arena::feet(foot);
    move_player(&mut app, first, feet + DVec3::new(0.0, 0.0, -2.0));
    // In the back wall.
    move_player(&mut app, second, feet + DVec3::Z);
    let tower = items::tagged(ItemKind::Chest, 1, "tower");
    app.world_mut()
        .get_mut::<Inventory>(first)
        .unwrap()
        .set_slot(36, tower);
    place(&mut client, Hand::Main, ground, Direction::Up);
    tick(&mut app, 60);
    let wall = BlockPos::new(foot.x, foot.y, foot.z + 1);
    assert_eq!(block(&app, wall), BlockState::AIR);
    move_player(&mut app, second, feet + DVec3::new(9.0, 0.0, 9.0));
    tick(&mut app, 20);
    assert!(block(&app, wall).to_kind().to_str().ends_with("_wool"));
}
