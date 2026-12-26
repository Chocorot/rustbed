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
        .query_filtered::<(&drops::Drop, &valence::entity::item::Stack), Without<Despawned>>();
    let stacks = query.iter(app.world());
    stacks
        .filter(|(drop, stack)| drop.site.is_none() && stack.0.item == ItemKind::IronIngot)
        .map(|(_, stack)| stack.0.count as u16)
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

#[test]
fn an_impossible_position_is_refused() {
    use valence::protocol::packets::play::{FullC2s, TeleportConfirmC2s};
    use valence::teleport::TeleportState;

    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    let feet = DVec3::new(0.5, 65.0, 9.5);
    move_player(&mut app, first, feet);
    let id = match_of(&app, Mode::Solo);
    let far = DVec3::new(8.5, 65.0, 9.5);
    let world = app.world_mut();
    let stack = ItemStack::new(ItemKind::Obsidian, 1, None);
    drops::spawn(&mut world.commands(), id, far, stack, 0);
    world.flush();
    app.update();
    for (position, yaw) in [
        (DVec3::splat(1e300), 0.0),
        (DVec3::splat(-1e300), f32::MAX),
        (DVec3::new(f64::from(i32::MAX), 65.0, 0.5), 0.0),
        (
            DVec3::new(0.5, f64::from(i32::MAX), f64::from(i32::MIN)),
            0.0,
        ),
    ] {
        // Valence ignores a client that has not confirmed its teleports.
        let state = app.world().get::<TeleportState>(first).unwrap();
        let next = state.teleport_id_counter();
        for id in next - state.pending_teleports()..next {
            client.send(&TeleportConfirmC2s {
                teleport_id: VarInt(id as i32),
            });
        }
        app.update();
        client.send(&FullC2s {
            position,
            yaw,
            pitch: 0.0,
            on_ground: true,
        });
        tick(&mut app, 2);
        assert_eq!(app.world().get::<Position>(first).unwrap().0, feet);
        assert_eq!(thrown(&mut app).len(), 1, "picked up from afar");
    }
}

#[test]
fn ones_own_tnt_does_not_take_the_kill_from_an_enemy() {
    let mut app = setup(true);
    let [(first, _, _), (second, _, _)] = solo(&mut app);
    record::<signals::PlayerDied>(&mut app);
    app.world_mut().send_event(Hurt {
        victim: first,
        attacker: Some(second),
        cause: Cause::Projectile,
        amount: 1.0,
        knockback: None,
    });
    tick(&mut app, 20);
    let mut death = Hurt::lethal(first, Cause::Explosion);
    death.attacker = Some(first);
    app.world_mut().send_event(death);
    tick(&mut app, 2);
    let died = &recorded::<signals::PlayerDied>(&app)[0];
    assert_eq!(died.killer, Some(second));
    assert!(died.assists.is_empty());
}

/// Sends the steps of a client that leaves a block this high above the floor, by
/// the vanilla fall, and returns the health it costs.
fn fall_from(height: f64, mut speed: f64, before: impl Fn(&mut App, Entity)) -> f32 {
    use valence::protocol::packets::play::{PositionAndOnGroundC2s, TeleportConfirmC2s};
    use valence::teleport::TeleportState;

    let mut app = setup(true);
    let [(first, mut client, _), _] = solo(&mut app);
    let floor = DVec3::new(0.5, 65.0, 9.5);
    let mut y = height;
    move_player(&mut app, first, floor + DVec3::Y * y);
    // Past the protection of a new life.
    tick(&mut app, 45);
    let state = app.world().get::<TeleportState>(first).unwrap();
    let next = state.teleport_id_counter();
    for id in next - state.pending_teleports()..next {
        client.send(&TeleportConfirmC2s {
            teleport_id: VarInt(id as i32),
        });
    }
    let mut step = |app: &mut App, y: f64, on_ground: bool| {
        client.send(&PositionAndOnGroundC2s {
            position: floor + DVec3::Y * y,
            on_ground,
        });
        app.update();
    };
    step(&mut app, y, true);
    before(&mut app, first);
    while y + speed > 0.0 {
        y += speed;
        speed = (speed - 0.08) * 0.98;
        step(&mut app, y, false);
    }
    step(&mut app, 0.0, true);
    app.update();
    STARTING_HEALTH - player(&app, first).health
}

#[test]
fn falls_hurt_as_in_vanilla() {
    const JUMP: f64 = 0.42;
    const STEP: f64 = -0.0784;
    for (height, speed, damage) in [
        (1.0, JUMP, 0.0),
        (2.0, JUMP, 0.0),
        (3.0, JUMP, 2.0),
        (4.0, JUMP, 2.0),
        (3.0, STEP, 0.0),
        (4.0, STEP, 1.0),
        (5.0, STEP, 2.0),
        (10.0, STEP, 7.0),
    ] {
        let hurt = fall_from(height, speed, |_, _| {});
        assert_eq!(hurt, damage, "{height} blocks, speed {speed}");
    }
}

#[test]
fn explosions_and_jump_boost_soften_a_fall() {
    let blown = fall_from(10.0, -0.0784, |app, entity| {
        app.world_mut().get_mut::<Player>(entity).unwrap().blown = true;
    });
    assert_eq!(blown, 3.5);
    let boosted = fall_from(10.0, -0.0784, |app, entity| {
        app.world_mut()
            .send_event(crate::game::effects::ApplyEffect {
                player: entity,
                effect: valence::protocol::status_effects::StatusEffect::JumpBoost,
                level: 2,
                ticks: 200,
            });
    });
    assert_eq!(boosted, 5.0);
}
