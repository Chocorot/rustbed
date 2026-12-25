use super::{Mob, Species};
use crate::game::support::*;

fn mobs(app: &mut App) -> Vec<(Species, DVec3, f32)> {
    let mut query = app.world_mut().query::<(&Mob, &Position)>();
    query
        .iter(app.world())
        .map(|(mob, position)| (mob.species, position.0, mob.health))
        .collect()
}

#[test]
fn a_bed_bug_hatches_where_the_snowball_lands_and_bites_an_enemy() {
    let mut app = setup(true);
    let [(first, _, _), (second, _, enemy)] = solo(&mut app);
    record::<crate::game::combat::Hurt>(&mut app);
    let spot = DVec3::from(enemy.spawn);
    move_player(&mut app, second, spot);
    let id = match_of(&app, Mode::Solo);
    app.world_mut().send_event(signals::ProjectileLanded {
        id,
        owner: first,
        item: ItemKind::Snowball,
        position: spot + DVec3::new(2.0, 0.0, 0.0),
        hit: None,
    });
    tick(&mut app, 60);
    let [(species, position, _)] = mobs(&mut app)[..] else {
        panic!("one bed bug");
    };
    assert_eq!(species, Species::BedBug);
    assert!(position.distance(spot) < 1.5, "{position} near {spot}");
    let bites = recorded::<crate::game::combat::Hurt>(&app);
    assert!(bites
        .iter()
        .any(|hurt| hurt.victim == second && hurt.attacker == Some(first)));
    // It does not live for long.
    tick(&mut app, 260);
    assert!(mobs(&mut app).is_empty());
}

#[test]
fn a_dream_defender_can_be_fought_off() {
    let mut app = setup(true);
    let [(first, mut one, base), (second, mut two, _)] = solo(&mut app);
    let floor = base.forge.get_in_direction(Direction::Down);
    move_player(
        &mut app,
        first,
        arena::feet(base.forge) + DVec3::new(0.0, 0.0, 2.0),
    );
    give(&mut app, first, 36, ItemKind::IronGolemSpawnEgg, 1);
    place(&mut one, Hand::Main, floor, Direction::Up);
    tick(&mut app, 3);
    assert_eq!(mobs(&mut app)[0].0, Species::DreamDefender);
    assert!(stack(&app, first, 36).item != ItemKind::IronGolemSpawnEgg);
    let mut golems = app.world_mut().query_filtered::<&EntityId, With<Mob>>();
    let target = golems.single(app.world()).get();
    let position = mobs(&mut app)[0].1;
    move_player(&mut app, second, position + DVec3::new(1.5, 0.0, 0.0));
    attack(&mut two, target);
    tick(&mut app, 2);
    assert_eq!(mobs(&mut app)[0].2, 95.0);
}

#[test]
fn the_bite_of_a_bed_bug_is_no_arrow() {
    let mut app = setup(true);
    let [(first, _, _), (second, _, enemy)] = solo(&mut app);
    record::<crate::game::combat::Hurt>(&mut app);
    record::<signals::ArrowHit>(&mut app);
    let spot = DVec3::from(enemy.spawn);
    move_player(&mut app, second, spot);
    let id = match_of(&app, Mode::Solo);
    app.world_mut().send_event(signals::ProjectileLanded {
        id,
        owner: first,
        item: ItemKind::Snowball,
        position: spot + DVec3::new(2.0, 0.0, 0.0),
        hit: None,
    });
    tick(&mut app, 60);
    assert!(!recorded::<crate::game::combat::Hurt>(&app).is_empty());
    assert!(recorded::<signals::ArrowHit>(&app).is_empty());
}
