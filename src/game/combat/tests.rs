use crate::game::support::*;

#[test]
fn combat_checks_blocking_hurt_window_and_independent_matches() {
    let mut app = setup(true);
    let (first, mut attacker) = connect(&mut app, "First");
    let (second, mut victim) = connect(&mut app, "Second");
    let (third, mut outsider) = connect(&mut app, "Third");
    let (_, mut fourth) = connect(&mut app, "Fourth");
    queue(&mut attacker, Mode::Solo);
    queue(&mut victim, Mode::Solo);
    queue(&mut outsider, Mode::Doubles);
    queue(&mut fourth, Mode::Doubles);
    tick(&mut app, START_DELAY + 41);
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 0.5));
    move_player(&mut app, second, DVec3::new(0.5, 65.0, 1.5));
    move_player(&mut app, third, DVec3::new(0.5, 65.0, 0.5));

    let entity_id = app.world().get::<EntityId>(second).unwrap().get();
    victim.send(&PlayerInteractItemC2s {
        hand: Hand::Off,
        sequence: VarInt(1),
    });
    attack(&mut attacker, entity_id);
    attack(&mut outsider, entity_id);
    app.update();
    assert_eq!(player(&app, second).health, 17.0);

    victim.send(&PlayerActionC2s {
        action: PlayerAction::ReleaseUseItem,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(2),
    });
    attack(&mut attacker, entity_id);
    app.update();
    assert_eq!(player(&app, second).health, 15.0);
    attack(&mut attacker, entity_id);
    tick(&mut app, 9);
    assert_eq!(player(&app, second).health, 15.0);
    attack(&mut attacker, entity_id);
    app.update();
    assert_eq!(player(&app, second).health, 10.0);
}

#[test]
fn hits_reach_as_far_as_the_client_allows() {
    let mut app = setup(true);
    let [(first, mut client, _), (second, _, _)] = solo(&mut app);
    let target = app.world().get::<EntityId>(second).unwrap().get();
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 0.5));
    for (distance, hits) in [(4.5, false), (3.29, true)] {
        move_player(&mut app, second, DVec3::new(0.5, 65.0, 0.5 + distance));
        attack(&mut client, target);
        app.update();
        let hurt = player(&app, second).health < STARTING_HEALTH;
        assert_eq!(hurt, hits, "{distance} blocks away");
    }
}
