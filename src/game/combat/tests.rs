use valence::inventory::InventoryKind;

use super::{defence, knockback, reduce, Cause, Defence};
use crate::game::support::*;
use valence::protocol::packets::play::client_command_c2s::ClientCommand;
use valence::protocol::packets::play::ClientCommandC2s;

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

    // Leather armor lets 18 of 25 parts through.
    let health = |app: &App, expected: f32| {
        let health = player(app, second).health;
        assert!(
            (health - expected).abs() < 0.001,
            "{health}, not {expected}"
        );
    };
    let entity_id = app.world().get::<EntityId>(second).unwrap().get();
    victim.send(&PlayerInteractItemC2s {
        hand: Hand::Off,
        sequence: VarInt(1),
    });
    attack(&mut attacker, entity_id);
    attack(&mut outsider, entity_id);
    app.update();
    health(&app, 17.84);

    victim.send(&PlayerActionC2s {
        action: PlayerAction::ReleaseUseItem,
        position: BlockPos::new(0, 0, 0),
        direction: Direction::Down,
        sequence: VarInt(2),
    });
    // Within the hurt window the same blow does nothing, blocked or not: as in
    // 1.8 it is compared before the sword softens it.
    attack(&mut attacker, entity_id);
    app.update();
    health(&app, 17.84);
    tick(&mut app, 9);
    health(&app, 17.84);
    attack(&mut attacker, entity_id);
    app.update();
    health(&app, 14.24);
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

#[test]
fn knockback_grows_with_a_sprint_and_keeps_part_of_the_motion() {
    let rules = Gameplay::default().combat;
    let still = |levels| knockback(&rules, DVec3::ZERO, DVec3::Z * 2.0, 0.0, levels);
    // Blocks per second: 0.4 a tick away and up.
    assert_eq!(still(0), Vec3::new(0.0, 8.0, 8.0));
    // A sprint adds 0.5 a tick where the attacker looks, and 0.1 up.
    assert_eq!(still(1), Vec3::new(0.0, 10.0, 18.0));
    assert_eq!(still(2), Vec3::new(0.0, 10.0, 28.0));
    // Running at the attacker takes half of that speed off the push.
    let running = knockback(&rules, DVec3::Z * -0.2, DVec3::Z, 0.0, 0);
    assert_eq!(running.z, 6.0);
    // A victim in a jump goes no higher than the cap.
    let jumping = knockback(&rules, DVec3::Y * 0.4, DVec3::Z, 0.0, 0);
    assert_eq!(jumping.y, rules.knockback_up_max);
    let broken = knockback(&rules, DVec3::NAN, DVec3::Z, f32::NAN, 1);
    assert_eq!(broken, Vec3::ZERO);
}

#[test]
fn a_sprint_counts_for_one_hit() {
    let mut app = setup(true);
    let [(first, mut client, _), (second, _, _)] = solo(&mut app);
    let target = app.world().get::<EntityId>(second).unwrap().get();
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 0.5));
    move_player(&mut app, second, DVec3::new(0.5, 65.0, 2.0));
    app.world_mut().get_mut::<Player>(first).unwrap().sprinting = true;
    attack(&mut client, target);
    app.update();
    assert!(!player(&app, first).sprinting);
}

fn sprint(client: &mut MockClientHelper, action: ClientCommand) {
    client.send(&ClientCommandC2s {
        entity_id: VarInt(0),
        action,
        jump_boost: VarInt(0),
    });
}

#[test]
fn a_hit_has_the_sprint_that_the_client_ends_right_after_it() {
    let mut app = setup(true);
    let [(first, mut client, _), (second, _, _)] = solo(&mut app);
    record::<super::Hurt>(&mut app);
    let target = app.world().get::<EntityId>(second).unwrap().get();
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 0.5));
    move_player(&mut app, second, DVec3::new(0.5, 65.0, 2.0));
    tick(&mut app, 3);
    // All in one tick, as clients send it.
    sprint(&mut client, ClientCommand::StartSprinting);
    attack(&mut client, target);
    sprint(&mut client, ClientCommand::StopSprinting);
    app.update();
    tick(&mut app, 12);
    attack(&mut client, target);
    // A sprint that starts after the hit is for the next one.
    sprint(&mut client, ClientCommand::StartSprinting);
    app.update();
    assert!(player(&app, first).sprinting);
    tick(&mut app, 12);
    attack(&mut client, target);
    app.update();
    let rules = Gameplay::default().combat;
    let pushed: Vec<_> = recorded::<super::Hurt>(&app)
        .iter()
        .map(|hurt| hurt.knockback.unwrap().z.round())
        .collect();
    let far = rules.knockback + rules.sprint_knockback;
    assert_eq!(pushed, [far, rules.knockback, far]);
}

#[test]
fn armor_and_protection_take_their_share_in_order() {
    let rules = Gameplay::default().combat;
    let reduced = |defence| reduce(&rules, 10.0, Cause::Melee, defence);
    let bare = Defence::default();
    assert_eq!(reduced(bare), 10.0);
    // Full diamond: 20 points, each worth 4 in 100.
    let diamond = Defence { armor: 20, ..bare };
    assert!((reduced(diamond) - 2.0).abs() < 1e-5);
    let blocking = Defence {
        blocking: true,
        ..bare
    };
    assert_eq!(reduced(blocking), 5.5);
    let resisting = Defence {
        resistance: 1,
        ..bare
    };
    assert_eq!(reduced(resisting), 8.0);
    // Protection 1 on four pieces: factor 4, of which 3 counts.
    let protected = Defence {
        protection: 4,
        ..bare
    };
    assert!((reduced(protected) - 8.8).abs() < 1e-5);
    // Armor does not soften a fall, and nothing softens the void.
    assert_eq!(reduce(&rules, 10.0, Cause::Fall, diamond), 10.0);
    assert_eq!(reduce(&rules, 10.0, Cause::Void, resisting), 10.0);

    let mut inventory = Inventory::new(InventoryKind::Player);
    for (slot, item) in [
        (5, ItemKind::LeatherHelmet),
        (6, ItemKind::LeatherChestplate),
        (7, ItemKind::DiamondLeggings),
        (8, ItemKind::DiamondBoots),
    ] {
        inventory.set_slot(slot, ItemStack::new(item, 1, None));
    }
    let worn = defence(&inventory, 1);
    assert_eq!((worn.armor, worn.protection), (13, 4));
}

#[test]
fn everyone_near_sees_a_critical_hit() {
    use valence::protocol::packets::play::EntityAnimationS2c;

    let mut app = setup(true);
    let [(first, mut client, _), (second, _victim, _)] = solo(&mut app);
    move_player(&mut app, first, DVec3::new(0.5, 65.0, 0.5));
    move_player(&mut app, second, DVec3::new(0.5, 65.0, 2.0));
    tick(&mut app, 2);
    app.world_mut().get_mut::<Player>(first).unwrap().fall_peak = 66.0;
    app.world_mut()
        .get_mut::<valence::entity::OnGround>(first)
        .unwrap()
        .0 = false;
    hush([&mut client]);
    let target = app.world().get::<EntityId>(second).unwrap().get();
    attack(&mut client, target);
    tick(&mut app, 2);
    // What goes to all who are near is framed for compression, which a mock
    // client does not know: it takes the packet for one with the number 0.
    let sparks = EntityAnimationS2c {
        entity_id: VarInt(target),
        animation: 4,
    };
    let mut body = Vec::new();
    sparks.encode_with_id(&mut body).unwrap();
    let frames = client.collect_received().0;
    assert!(frames.iter().any(|frame| frame.body[..] == body[..]));
}
