use rand::rngs::StdRng;
use rand::SeedableRng;
use valence::entity::Velocity;

use super::{broken, effect, Blast, Blasts};
use crate::game::matches::MatchId;
use crate::game::support::*;
use crate::map::Blocks;

fn blast(id: MatchId, position: DVec3, item: ItemKind) -> Blast {
    Blast {
        id,
        owner: None,
        team: None,
        position,
        item,
    }
}

fn gone(world: &Blocks, placed: bool) -> usize {
    let center = DVec3::new(0.5, 65.5, 0.5);
    let mut rng = StdRng::seed_from_u64(1);
    broken(world, center, 4.0, &mut rng, |_| placed).len()
}

#[test]
fn glass_shields_what_is_behind_it_and_the_map_stays() {
    let wool = BlockPos::new(2, 65, 0);
    let mut world = Blocks::default();
    world.set(wool, BlockState::WHITE_WOOL);
    assert_eq!(gone(&world, true), 1);
    assert_eq!(gone(&world, false), 0);
    // A pane of blast-proof glass all around the middle.
    for x in -1..=1 {
        for y in 64..=66 {
            for z in -1..=1 {
                if (x, y, z) != (0, 65, 0) {
                    world.set(BlockPos::new(x, y, z), BlockState::WHITE_STAINED_GLASS);
                }
            }
        }
    }
    assert_eq!(gone(&world, true), 0);
}

/// How high the push of one tick carries a player, by the vanilla fall.
fn height(mut speed: f64) -> f64 {
    let mut height = 0.0;
    while speed > 0.0 {
        height += speed;
        speed = (speed - 0.08) * 0.98;
    }
    height
}

#[test]
fn a_fireball_at_the_feet_makes_a_high_jump() {
    let rules = Gameplay::default().projectiles;
    let feet = DVec3::new(0.5, 65.0, 0.5);
    let id = MatchId::PLACEHOLDER;
    let at = blast(id, feet + DVec3::Y * 0.1, ItemKind::FireCharge);
    let (push, damage) = effect(&Blocks::default(), &rules, &at, feet).unwrap();
    let height = height(push.y);
    assert!((3.0..9.0).contains(&height), "{height} blocks");
    assert!(damage > 0.0 && damage <= rules.fireball_damage);
    let far = blast(id, feet + DVec3::X * 20.0, ItemKind::Tnt);
    assert!(effect(&Blocks::default(), &rules, &far, feet).is_none());
}

#[test]
fn an_explosion_throws_and_breaks_only_placed_blocks() {
    let mut app = setup(true);
    let [(first, _, _), _] = solo(&mut app);
    let feet = DVec3::new(0.5, 65.0, 9.5);
    move_player(&mut app, first, feet);
    let wool = BlockPos::new(2, 65, 9);
    let floor = BlockPos::new(2, 64, 9);
    let id = match_of(&app, Mode::Solo);
    set_block(&mut app, Mode::Solo, wool, BlockState::WHITE_WOOL);
    app.world_mut()
        .get_mut::<Match>(id)
        .unwrap()
        .placed
        .insert(wool);
    let stone = block(&app, floor);
    assert!(!stone.is_air());
    let at = DVec3::new(1.5, 65.1, 9.5);
    let mut own = blast(id, at, ItemKind::FireCharge);
    own.owner = Some(first);
    app.world_mut().resource_mut::<Blasts>().0.push_back(own);
    app.update();
    assert!(block(&app, wool).is_air());
    assert_eq!(block(&app, floor), stone);
    let health = player(&app, first).health;
    assert!(health < STARTING_HEALTH && health > STARTING_HEALTH - 5.0);
    assert!(player(&app, first).blown);
    assert!(app.world().get::<Velocity>(first).is_some());
}
