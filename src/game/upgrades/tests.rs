use super::Upgrades;
use crate::game::effects::ApplyEffect;
use crate::game::signals::{PurchaseRefused, Refusal};
use crate::game::support::*;
use valence::inventory::OpenInventory;
use valence::protocol::status_effects::StatusEffect;

fn upgrades(app: &App, entity: Entity) -> Upgrades {
    let team = player(app, entity).team.unwrap();
    round(app, Mode::Solo).teams[team].upgrades
}

#[test]
fn upgrades_go_level_by_level_and_traps_cost_more_each_time() {
    let mut app = setup(true);
    let [(first, _client, base), _] = solo(&mut app);
    record::<PurchaseRefused>(&mut app);
    move_player(&mut app, first, arena::feet(base.upgrades));
    give(&mut app, first, 9, ItemKind::Diamond, 64);
    for line in ["protection", "protection", "forge", "sharpness"] {
        buy(&mut app, first, line);
        tick(&mut app, 2);
    }
    let diamonds = |app: &App| item(app, first, 9).1;
    assert_eq!(diamonds(&app), 64 - 2 - 4 - 2 - 4);
    assert_eq!(upgrades(&app, first).protection, 2);
    // The team's armor and swords show it at once.
    let level = |slot, name| crate::game::items::enchantment(&stack(&app, first, slot), name);
    assert_eq!(level(5, "protection"), 2);
    assert_eq!(level(36, "sharpness"), 1);
    buy(&mut app, first, "sharpness");
    tick(&mut app, 2);
    assert_eq!(
        recorded::<PurchaseRefused>(&app)[0].refusal,
        Refusal::AlreadyOwned
    );
    for line in ["its_a_trap", "alarm_trap", "miner_fatigue", "its_a_trap"] {
        buy(&mut app, first, line);
        tick(&mut app, 2);
    }
    assert_eq!(diamonds(&app), 64 - 12 - 1 - 2 - 4);
    // It's a Trap!, the Alarm Trap and the Miner Fatigue Trap.
    assert_eq!(upgrades(&app, first).traps, [0, 2, 3].map(Some));

    // The menu shows each of them as itself.
    visit(&mut app, first, true);
    let menu = app.world().get::<OpenInventory>(first).unwrap().entity;
    let menu = app.world().get::<Inventory>(menu).unwrap();
    let queue = [39, 40, 41].map(|slot| menu.slot(slot).item);
    let icons = [
        ItemKind::TripwireHook,
        ItemKind::RedstoneTorch,
        ItemKind::IronPickaxe,
    ];
    assert_eq!(queue, icons);
}

#[test]
fn a_trap_goes_off_once_for_an_enemy_and_then_waits() {
    let mut app = setup(true);
    let [(first, _client, base), (second, _, _)] = solo(&mut app);
    record::<signals::TrapTriggered>(&mut app);
    record::<ApplyEffect>(&mut app);
    move_player(&mut app, first, arena::feet(base.upgrades));
    give(&mut app, first, 9, ItemKind::Diamond, 3);
    for line in ["its_a_trap", "counter_offensive"] {
        buy(&mut app, first, line);
        tick(&mut app, 2);
    }
    // A drink of milk keeps a player unnoticed.
    app.world_mut()
        .entity_mut(second)
        .insert(crate::game::traps::TrapImmunity(i64::MAX));
    move_player(&mut app, second, arena::feet(base.bed.foot) + DVec3::Y);
    tick(&mut app, 2);
    assert!(recorded::<signals::TrapTriggered>(&app).is_empty());

    app.world_mut()
        .entity_mut(second)
        .remove::<crate::game::traps::TrapImmunity>();
    tick(&mut app, 5);
    let sprung = recorded::<signals::TrapTriggered>(&app);
    assert_eq!(sprung.len(), 1);
    assert_eq!(
        (sprung[0].trap.as_str(), sprung[0].intruder),
        ("It's a Trap!", second)
    );
    let blinded = recorded::<ApplyEffect>(&app)
        .iter()
        .any(|apply| apply.player == second && apply.effect == StatusEffect::Blindness);
    assert!(blinded);
    assert_eq!(upgrades(&app, first).traps[0], Some(1));
}

#[test]
fn haste_and_the_heal_pool_reach_the_team() {
    let mut app = setup(true);
    let [(first, _client, base), _] = solo(&mut app);
    record::<ApplyEffect>(&mut app);
    move_player(&mut app, first, arena::feet(base.upgrades));
    give(&mut app, first, 9, ItemKind::Diamond, 3);
    for line in ["haste", "heal_pool"] {
        buy(&mut app, first, line);
    }
    tick(&mut app, 2);
    move_player(&mut app, first, arena::feet(base.bed.foot) + DVec3::Y);
    tick(&mut app, 25);
    let given: Vec<_> = recorded::<ApplyEffect>(&app)
        .iter()
        .filter(|apply| apply.player == first)
        .map(|apply| apply.effect)
        .collect();
    assert!(given.contains(&StatusEffect::Haste));
    assert!(given.contains(&StatusEffect::Regeneration));
}
