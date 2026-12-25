use valence::protocol::status_effects::StatusEffect;

use crate::game::effects::ApplyEffect;
use crate::game::support::*;
use crate::game::traps::TrapImmunity;

fn use_item(client: &mut MockClientHelper) {
    client.send(&PlayerInteractItemC2s {
        hand: Hand::Main,
        sequence: VarInt(1),
    });
}

#[test]
fn drinks_and_apples_take_their_time() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    record::<ApplyEffect>(&mut app);
    move_player(&mut app, first, arena::feet(base.shop));
    give(&mut app, first, 9, ItemKind::Emerald, 2);
    command(&mut client, "buy invisibility");
    tick(&mut app, 2);
    // The sword holds slot 36, so the potion is next to it.
    assert_eq!(item(&app, first, 37), (ItemKind::Potion, 1));
    client.send(&UpdateSelectedSlotC2s { slot: 1 });
    use_item(&mut client);
    tick(&mut app, 20);
    assert_eq!(item(&app, first, 37), (ItemKind::Potion, 1));
    tick(&mut app, 15);
    assert!(stack(&app, first, 37).is_empty());
    let applied = recorded::<ApplyEffect>(&app);
    assert_eq!(
        (applied[0].effect, applied[0].ticks),
        (StatusEffect::Invisibility, 600)
    );

    // Changing the held item stops a meal.
    give(&mut app, first, 37, ItemKind::GoldenApple, 2);
    use_item(&mut client);
    tick(&mut app, 5);
    client.send(&UpdateSelectedSlotC2s { slot: 0 });
    tick(&mut app, 40);
    assert_eq!(item(&app, first, 37), (ItemKind::GoldenApple, 2));

    give(&mut app, first, 37, ItemKind::MilkBucket, 1);
    client.send(&UpdateSelectedSlotC2s { slot: 1 });
    use_item(&mut client);
    tick(&mut app, 36);
    assert!(app.world().get::<TrapImmunity>(first).is_some());
}

#[test]
fn water_is_placed_for_a_while() {
    let mut app = setup(true);
    let [(first, mut client, base), _] = solo(&mut app);
    // A block of its own, in the open.
    let floor = BlockPos::new(base.forge.x, base.forge.y + 8, base.forge.z);
    set_block(&mut app, Mode::Solo, floor, BlockState::STONE);
    let pos = floor.get_in_direction(Direction::Up);
    move_player(
        &mut app,
        first,
        arena::feet(pos) + DVec3::new(0.0, 0.0, 2.0),
    );
    give(&mut app, first, 36, ItemKind::WaterBucket, 1);
    place(&mut client, Hand::Main, floor, Direction::Up);
    tick(&mut app, 2);
    assert_eq!(block(&app, pos).to_kind(), BlockKind::Water);
    tick(&mut app, 110);
    assert_eq!(block(&app, pos), BlockState::AIR);
}

#[test]
fn a_tracker_offers_enemy_teams() {
    let mut app = setup(true);
    let [(first, mut client, _), (second, _, _)] = solo(&mut app);
    let compass = crate::game::items::tagged(ItemKind::Compass, 1, "compass");
    app.world_mut()
        .get_mut::<Inventory>(first)
        .unwrap()
        .set_slot(37, compass);
    client.send(&UpdateSelectedSlotC2s { slot: 1 });
    use_item(&mut client);
    tick(&mut app, 3);
    let enemy = player(&app, second).team.unwrap();
    client.send(&click(&app, first, enemy as i16, 0, ClickMode::Click));
    tick(&mut app, 3);
    let tracking = app.world().get::<super::Tracking>(first).unwrap();
    assert_eq!(tracking.0, enemy);
}
