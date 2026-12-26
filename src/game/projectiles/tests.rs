use valence::protocol::packets::play::player_action_c2s::PlayerAction;

use super::{charge, fits, fly, landing, Flight};
use crate::game::support::*;
use crate::map::Blocks;

fn flying(app: &mut App) -> Vec<Flight> {
    let mut query = app
        .world_mut()
        .query_filtered::<&Flight, Without<Despawned>>();
    query.iter(app.world()).cloned().collect()
}

fn right_click(client: &mut MockClientHelper) {
    client.send(&PlayerInteractItemC2s {
        hand: Hand::Main,
        sequence: VarInt(1),
    });
}

fn release(client: &mut MockClientHelper) {
    client.send(&PlayerActionC2s {
        action: PlayerAction::ReleaseUseItem,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(2),
    });
}

/// Stands on the middle island, looking along +z.
fn aim(app: &mut App, entity: Entity, z: f64, pitch: f32) {
    move_player(app, entity, DVec3::new(0.5, 65.0, z));
    let mut look = app.world_mut().get_mut::<Look>(entity).unwrap();
    (look.yaw, look.pitch) = (0.0, pitch);
}

#[test]
fn a_bow_charges_as_in_vanilla() {
    assert_eq!(charge(0, 20), None);
    assert_eq!(charge(2, 20), None);
    assert!(charge(3, 20).is_some());
    assert!((charge(10, 20).unwrap() - 1.25 / 3.0).abs() < 1e-9);
    assert_eq!(charge(20, 20), Some(1.0));
    assert_eq!(charge(i64::MAX, 20), Some(1.0));
    assert_eq!(charge(-5, 0), None);
}

#[test]
fn arrows_and_throws_fly_as_in_vanilla() {
    let rules = Gameplay::default().projectiles;
    for (item, speed, gravity) in [(ItemKind::Arrow, 3.0, 0.05), (ItemKind::Egg, 1.5, 0.03)] {
        let mut velocity = DVec3::Z * speed;
        let mut position = DVec3::ZERO;
        for _ in 0..3 {
            position += velocity;
            velocity = fly(&rules, item, velocity, false);
        }
        let z = speed * (1.0 + 0.99 + 0.99 * 0.99);
        let y = -gravity - (gravity * 0.99 + gravity);
        assert!(
            position.distance(DVec3::new(0.0, y, z)) < 1e-6,
            "{position}"
        );
    }
}

#[test]
fn a_pearl_never_lands_inside_blocks() {
    let mut world = Blocks::default();
    for y in 60..70 {
        world.set(BlockPos::new(0, y, 5), BlockState::STONE);
    }
    world.set(BlockPos::new(0, 63, 4), BlockState::STONE);
    let hit = DVec3::new(0.5, 64.2, 4.99);
    let feet = landing(&world, hit, DVec3::Z).unwrap();
    assert!(fits(&world, feet), "{feet}");
    assert!(feet.distance(hit) < 2.0);
}

#[test]
fn a_bow_takes_an_arrow_and_hurts_who_it_hits() {
    let mut app = setup(true);
    let [(first, mut client, _), (second, _, _)] = solo(&mut app);
    record::<signals::ArrowHit>(&mut app);
    aim(&mut app, first, 2.5, 0.0);
    move_player(&mut app, second, DVec3::new(0.5, 65.0, 8.5));
    give(&mut app, first, 36, ItemKind::Bow, 1);
    give(&mut app, first, 9, ItemKind::Arrow, 3);
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    tick(&mut app, 2);
    right_click(&mut client);
    tick(&mut app, 25);
    release(&mut client);
    tick(&mut app, 1);
    assert_eq!(item(&app, first, 9), (ItemKind::Arrow, 2));
    tick(&mut app, 6);
    let health = player(&app, second).health;
    // Leather armor lets 18 of 25 parts through.
    assert!((9.0..=16.0).contains(&health), "{health}");
    assert_eq!(recorded::<signals::ArrowHit>(&app)[0].health, health);
    assert!(flying(&mut app).is_empty());
}

#[test]
fn a_fireball_cools_down_and_spam_does_nothing() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    aim(&mut app, first, 2.5, -80.0);
    give(&mut app, first, 36, ItemKind::FireCharge, 5);
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    app.update();
    for _ in 0..50 {
        right_click(&mut client);
    }
    tick(&mut app, 2);
    assert_eq!(flying(&mut app).len(), 1);
    assert_eq!(item(&app, first, 36).1, 4);
}

#[test]
fn placed_tnt_is_lit_and_goes_off() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    record::<signals::Exploded>(&mut app);
    aim(&mut app, first, 9.5, 0.0);
    give(&mut app, first, 36, ItemKind::Tnt, 1);
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    app.update();
    let floor = BlockPos::new(0, 64, 11);
    place(&mut client, Hand::Main, floor, Direction::Up);
    app.update();
    assert_eq!(flying(&mut app).len(), 1);
    assert!(block(&app, floor.get_in_direction(Direction::Up)).is_air());
    tick(&mut app, 60);
    assert_eq!(recorded::<signals::Exploded>(&app).len(), 1);
    assert!(flying(&mut app).is_empty());
    assert!(!block(&app, floor).is_air());
}

#[test]
fn a_bridge_egg_lays_wool_behind_it_and_a_pearl_moves_its_thrower() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    record::<signals::BlockPlaced>(&mut app);
    aim(&mut app, first, 2.5, -10.0);
    give(&mut app, first, 36, ItemKind::Egg, 1);
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    app.update();
    right_click(&mut client);
    tick(&mut app, 60);
    let laid = recorded::<signals::BlockPlaced>(&app).to_vec();
    assert!(!laid.is_empty());
    for placed in laid {
        assert_eq!(block(&app, placed.pos), base.wool().1);
        assert!(round(&app, Mode::Solo).placed.contains(&placed.pos));
    }

    let start = DVec3::new(0.5, 65.0, 2.5);
    aim(&mut app, first, 2.5, 20.0);
    give(&mut app, first, 36, ItemKind::EnderPearl, 1);
    app.update();
    right_click(&mut client);
    tick(&mut app, 40);
    let feet = app.world().get::<Position>(first).unwrap().0;
    assert!(feet.z > start.z + 1.0, "{feet}");
    assert!(fits(arena_layer(&app, Mode::Solo), feet), "{feet}");
    assert!(player(&app, first).health < STARTING_HEALTH);
}

#[test]
fn a_pearl_does_not_go_through_a_ceiling() {
    let mut world = Blocks::default();
    for x in -3..=3 {
        for z in -3..=3 {
            world.set(BlockPos::new(x, 63, z), BlockState::STONE);
            world.set(BlockPos::new(x, 67, z), BlockState::STONE);
        }
    }
    let hit = DVec3::new(0.5, 67.0, 0.5);
    let feet = landing(&world, hit, DVec3::Y).unwrap();
    assert!((64.0..66.0).contains(&feet.y), "{feet}");
}

#[test]
fn tnt_spares_the_team_of_an_owner_who_left() {
    let mut app = setup(true);
    let mut players = ["First", "Second", "Third"].map(|name| {
        let (entity, mut client) = connect(&mut app, name);
        queue(&mut client, Mode::Solo);
        (entity, client)
    });
    tick(&mut app, START_DELAY + 42);
    let [first, second] = [players[0].0, players[1].0];
    let team = player(&app, first).team;
    app.world_mut().get_mut::<Player>(second).unwrap().team = team;
    record::<signals::Exploded>(&mut app);
    aim(&mut app, first, 9.5, 0.0);
    move_player(&mut app, second, DVec3::new(2.5, 65.0, 11.5));
    give(&mut app, first, 36, ItemKind::Tnt, 1);
    players[0].1.send(&UpdateSelectedSlotC2s { slot: 0 });
    app.update();
    let floor = BlockPos::new(0, 64, 11);
    place(&mut players[0].1, Hand::Main, floor, Direction::Up);
    app.update();
    assert_eq!(flying(&mut app).len(), 1);
    app.world_mut().entity_mut(first).insert(Despawned);
    tick(&mut app, 60);
    assert_eq!(recorded::<signals::Exploded>(&app).len(), 1);
    assert_eq!(player(&app, second).health, STARTING_HEALTH);
}

#[test]
fn a_bow_drawn_before_a_death_is_not_drawn_after_it() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    let armed = |app: &mut App| {
        give(app, first, 36, ItemKind::Bow, 1);
        give(app, first, 9, ItemKind::Arrow, 3);
    };
    armed(&mut app);
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    tick(&mut app, 2);
    right_click(&mut client);
    tick(&mut app, 2);
    let death = crate::game::combat::Hurt::lethal(first, crate::game::combat::Cause::Void);
    app.world_mut().send_event(death);
    tick(&mut app, RESPAWN_DELAY + 5);
    assert_eq!(player(&app, first).life, Life::Alive);
    armed(&mut app);
    right_click(&mut client);
    app.update();
    release(&mut client);
    app.update();
    assert!(flying(&mut app).is_empty(), "shot without drawing");
}

/// `cargo test --release -- --ignored stress --nocapture`
#[test]
#[ignore = "a measurement, not a check"]
fn stress_of_many_things_in_the_air() {
    let mut app = setup(true);
    let mut players: Vec<_> = (0..16)
        .map(|index| connect(&mut app, &format!("Player{index}")))
        .collect();
    for (_, client) in &mut players {
        queue(client, Mode::Doubles);
    }
    tick(&mut app, START_DELAY + 62);
    let id = match_of(&app, Mode::Doubles);
    for (index, (entity, _)) in players.iter().enumerate() {
        let at = DVec3::new(index as f64 - 8.0, 65.0, 0.5);
        move_player(&mut app, *entity, at);
    }
    let owner = players[0].0;
    let world = app.world_mut();
    let mut commands = world.commands();
    let spot = |index: usize| {
        let angle = index as f64 * 0.7;
        DVec3::new(angle.cos(), 0.0, angle.sin())
    };
    for index in 0..500 {
        let stack = ItemStack::new(ItemKind::Obsidian, 1, None);
        let at = DVec3::new(0.5, 70.0, 0.5) + spot(index) * (index % 10) as f64;
        let velocity = spot(index) * 0.2 + DVec3::Y * 0.2;
        drops::toss(&mut commands, id, at, velocity, stack, i64::MAX / 2);
    }
    for index in 0..100 {
        let flight = Flight {
            id,
            owner,
            team: 0,
            item: ItemKind::Arrow,
            position: DVec3::new(0.5, 75.0, 0.5),
            velocity: spot(index) * 0.5 + DVec3::Y * 1.5,
            born: 0,
            stuck: None,
            start: DVec3::ZERO,
            laid: 0,
            wool: BlockState::WHITE_WOOL,
            power: 0,
            punch: 0,
            flame: false,
            critical: false,
        };
        super::launch(&mut commands, flight, 0);
    }
    world.flush();
    for phase in ["in the air", "lying"] {
        let mut times: Vec<_> = (0..100)
            .map(|_| {
                let start = std::time::Instant::now();
                app.update();
                let taken = start.elapsed();
                for (_, client) in &mut players {
                    client.collect_received();
                    client.clear_received();
                }
                taken
            })
            .collect();
        times.sort();
        let mean = times.iter().sum::<std::time::Duration>() / 100;
        println!(
            "{phase}: mean {mean:?}, p95 {:?}, worst {:?}",
            times[94], times[99]
        );
        tick(&mut app, 60);
    }
}

/// Shoots a fireball and says how fast the one who shot it is thrown.
fn fireball_jump(app: &mut App, entity: Entity, client: &mut MockClientHelper, at: DVec3) -> Vec3 {
    use valence::protocol::packets::play::EntityVelocityUpdateS2c;
    move_player(app, entity, at);
    give(app, entity, 36, ItemKind::FireCharge, 1);
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    tick(app, 12);
    hush([&mut *client]);
    right_click(client);
    tick(app, 8);
    let frames = client.collect_received().0;
    let push = frames
        .iter()
        .filter(|frame| frame.id == EntityVelocityUpdateS2c::ID)
        .map(|frame| frame.decode::<EntityVelocityUpdateS2c>().unwrap())
        .find(|packet| packet.entity_id.0 == 0)
        .unwrap_or_else(|| panic!("no push at {at}"));
    Vec3::from(push.velocity.0.map(|part| f32::from(part) / 400.0))
}

#[test]
fn a_fireball_at_a_block_always_pushes() {
    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    app.world_mut().get_mut::<Player>(first).unwrap().health = 1000.0;
    // On the floor, at many places and angles, as each rounds differently.
    for step in 0..24 {
        let offset = f64::from(step) * 0.037;
        aim(&mut app, first, 0.0, 60.0 + step as f32 * 1.25);
        let at = DVec3::new(0.3 + offset, 65.0, 2.2 + offset);
        let push = fireball_jump(&mut app, first, &mut client, at);
        assert!(push.y > 5.0, "{push} at {at}");
    }
    // And at a wall in front of the eyes.
    for y in 65..68 {
        for x in -2..3 {
            set_block(
                &mut app,
                Mode::Solo,
                BlockPos::new(x, y, 5),
                BlockState::STONE,
            );
        }
    }
    for step in 0..8 {
        aim(&mut app, first, 0.0, step as f32);
        let at = DVec3::new(0.5, 65.0, 3.2 + f64::from(step) * 0.07);
        let push = fireball_jump(&mut app, first, &mut client, at);
        assert!(push.z < -4.0, "{push} at {at}");
    }
}
