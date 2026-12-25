use super::*;
use crate::map::Blocks;

fn small(bottom: DVec3) -> Aabb {
    Aabb::from_bottom_size(bottom, DVec3::splat(0.25))
}

#[test]
fn a_falling_box_stops_on_the_shape_of_a_block() {
    let mut world = Blocks::default();
    world.set([0, 0, 0], BlockState::STONE);
    world.set([2, 0, 0], BlockState::RED_BED);
    for (x, top) in [(0.5, 1.0), (2.5, 0.5625)] {
        let motion = collide(
            &world,
            small(DVec3::new(x, 3.0, 0.5)),
            DVec3::new(0.0, -5.0, 0.0),
        );
        assert!((3.0 + motion.offset.y - top).abs() < 1e-6, "{motion:?}");
        assert_eq!(motion.hit, [false, true, false]);
    }
}

#[test]
fn a_box_slides_along_a_wall_and_passes_beside_it() {
    let mut world = Blocks::default();
    world.set([2, 0, 0], BlockState::STONE);
    let start = small(DVec3::new(0.5, 0.25, 0.5));
    let motion = collide(&world, start, DVec3::new(3.0, 0.0, 0.2));
    assert!((motion.offset.x - 1.375).abs() < 1e-6, "{motion:?}");
    assert_eq!(motion.offset.z, 0.2);
    assert_eq!(motion.hit, [true, false, false]);

    let beside = small(DVec3::new(0.5, 0.25, 2.5));
    let motion = collide(&world, beside, DVec3::new(3.0, 0.0, 0.0));
    assert_eq!(motion.offset.x, 3.0);
    assert_eq!(motion.hit, [false; 3]);
}

#[test]
fn a_box_resting_on_the_floor_can_still_move() {
    let mut world = Blocks::default();
    for x in 0..4 {
        world.set([x, 0, 0], BlockState::STONE);
    }
    let start = small(DVec3::new(0.5, 1.0, 0.5));
    let motion = collide(&world, start, DVec3::new(2.0, -0.1, 0.0));
    assert_eq!(motion.offset, DVec3::new(2.0, 0.0, 0.0));
    assert_eq!(motion.hit, [false, true, false]);
}

#[test]
fn sight_goes_over_a_bed_and_not_through_a_wall() {
    let mut world = Blocks::default();
    world.set([1, 0, 0], BlockState::RED_BED);
    let from = DVec3::new(0.5, 0.8, 0.5);
    let to = DVec3::new(2.5, 0.8, 0.5);
    assert!(line_of_sight(&world, from, to, None));
    let low = DVec3::Y * 0.5;
    assert!(!line_of_sight(&world, from - low, to - low, None));
    world.set([1, 0, 0], BlockState::STONE);
    assert!(!line_of_sight(&world, from, to, None));
    assert!(line_of_sight(
        &world,
        from,
        to,
        Some(BlockPos::new(1, 0, 0))
    ));
}
