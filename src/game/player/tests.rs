use crate::game::combat::{Cause, Hurt};
use crate::game::support::*;

#[test]
fn changing_world_sends_the_position_and_items_after_the_respawn() {
    let mut app = setup(true);
    let (first, mut first_client) = connect(&mut app, "First");
    let (_, mut second_client) = connect(&mut app, "Second");
    // A new client needs no respawn, so both are in the lobby first.
    tick(&mut app, 2);
    queue(&mut first_client, Mode::Solo);
    queue(&mut second_client, Mode::Solo);
    first_client.send(&UpdateSelectedSlotC2s { slot: 4 });
    tick(&mut app, 3);
    // Joining a queue changes world, to the empty-handed waiting area.
    let waiting = DVec3::from(round(&app, Mode::Solo).map.waiting_spawn);
    // The item that leaves the queue.
    assert_placed_after_respawn(&mut second_client, waiting, 1);

    tick(&mut app, START_DELAY);
    let base = base_of(Mode::Solo, player(&app, first).seat().unwrap().team);
    let selected = first_client.collect_received();
    let mut selected = selected.0.iter();
    let selected = selected.rfind(|frame| frame.id == UpdateSelectedSlotS2c::ID);
    let selected = selected.unwrap().decode::<UpdateSelectedSlotS2c>().unwrap();
    assert_eq!(selected.slot, 0);
    first_client.clear_received();
    // The start stays in the same world. The sword and the shield.
    let frames = second_client.collect_received().0;
    second_client.clear_received();
    assert!(!frames.iter().any(|frame| frame.id == PlayerRespawnS2c::ID));
    // The sword, the shield and four pieces of armor.
    assert_placed(&frames, base_of(Mode::Solo, 1).spawn.into(), 6);
    assert_eq!(
        app.world().get::<Position>(first).unwrap().0,
        DVec3::from(base.spawn)
    );

    command(&mut first_client, "lobby");
    tick(&mut app, 3);
    assert_placed_after_respawn(&mut first_client, LOBBY.into(), 0);
    assert_eq!(
        app.world().get::<GameMode>(first),
        Some(&GameMode::Adventure)
    );

    // Already in the lobby: a respawn would move the client to 0, 0.
    command(&mut first_client, "lobby");
    tick(&mut app, 3);
    let received = first_client.collect_received();
    received.assert_count::<PlayerRespawnS2c>(0);
}

#[test]
fn players_reach_the_lobby_with_full_health() {
    let mut app = setup(true);
    let (_, mut client) = connect(&mut app, "First");
    tick(&mut app, 5);
    let received = client.collect_received();
    let health: Vec<_> = received
        .0
        .iter()
        .filter(|frame| frame.id == HealthUpdateS2c::ID)
        .map(|frame| frame.decode::<HealthUpdateS2c>().unwrap().health)
        .collect();
    assert_eq!(health.last(), Some(&STARTING_HEALTH), "sent {health:?}");
}

fn iron(app: &App, entity: Entity) -> u16 {
    let inventory = app.world().get::<Inventory>(entity).unwrap();
    crate::game::items::balance(inventory, ItemKind::IronIngot)
}

fn lying_iron(app: &mut App) -> u16 {
    let mut query = app
        .world_mut()
        .query_filtered::<&valence::entity::item::Stack, (With<drops::Loose>, Without<Despawned>)>(
        );
    let stacks = query.iter(app.world());
    stacks
        .filter(|stack| stack.0.item == ItemKind::IronIngot)
        .map(|stack| stack.0.count as u16)
        .sum()
}

#[test]
fn resources_go_to_the_killer_or_drop_or_are_lost() {
    for (cause, killed, got, lies) in [
        (Cause::Melee, true, 70, 0),
        (Cause::Fall, false, 0, 70),
        (Cause::Void, false, 0, 0),
        (Cause::Void, true, 70, 0),
    ] {
        let mut app = setup(true);
        let [(first, _, _), (second, _, _)] = solo(&mut app);
        move_player(&mut app, first, DVec3::new(0.5, 65.0, 9.5));
        move_player(&mut app, second, DVec3::new(8.5, 65.0, 9.5));
        give(&mut app, first, 9, ItemKind::IronIngot, 64);
        give(&mut app, first, 10, ItemKind::IronIngot, 6);
        let mut death = Hurt::lethal(first, cause);
        death.attacker = killed.then_some(second);
        app.world_mut().send_event(death);
        tick(&mut app, 2);
        assert_eq!(iron(&app, second), got, "{cause:?}");
        assert_eq!(lying_iron(&mut app), lies, "{cause:?}");
        assert_eq!(iron(&app, first), 0);
    }
}

#[test]
fn the_dead_wait_above_the_map_and_count_down() {
    let mut app = setup(true);
    let [(first, _, _), _] = solo(&mut app);
    record::<signals::RespawnCountdown>(&mut app);
    app.world_mut().send_event(Hurt::lethal(first, Cause::Void));
    tick(&mut app, 2);
    assert_eq!(
        *app.world().get::<GameMode>(first).unwrap(),
        GameMode::Spectator
    );
    let above = round(&app, Mode::Solo).map.spectator_spawn;
    assert_eq!(app.world().get::<Position>(first).unwrap().0, above.into());
    tick(&mut app, RESPAWN_DELAY + 2);
    let seconds: Vec<_> = recorded::<signals::RespawnCountdown>(&app)
        .iter()
        .map(|countdown| countdown.seconds)
        .collect();
    assert_eq!(seconds, [5, 4, 3, 2, 1]);
    assert_eq!(player(&app, first).life, Life::Alive);
}
