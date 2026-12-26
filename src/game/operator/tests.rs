use valence::entity::lightning::LightningEntity;

use super::{Bolt, BOLT_TICKS};
use crate::game::signals::PlayerDied;
use crate::game::support::*;

fn op(app: &mut App, name: &str) {
    let mut settings = app.world_mut().resource_mut::<Settings>();
    settings.admins.push(name.into());
}

fn bolts(app: &mut App) -> usize {
    let world = app.world_mut();
    let mut bolts = world.query::<(&Bolt, &LightningEntity)>();
    bolts.iter(world).count()
}

#[test]
fn lightning_takes_five_hearts_through_armor_and_protection() {
    let mut app = setup(true);
    let [(first, mut boss, _), (second, mut other, _)] = solo(&mut app);
    op(&mut app, "First");
    command(&mut other, "smite First");
    tick(&mut app, 2);
    assert_eq!(player(&app, first).health, STARTING_HEALTH);
    assert_eq!(bolts(&mut app), 0);

    for slot in [5, 6, 7, 8] {
        give(&mut app, second, slot, ItemKind::DiamondChestplate, 1);
    }
    let mut protected = app.world_mut().get_mut::<Player>(second).unwrap();
    protected.protected_until = i64::MAX;
    command(&mut boss, "smite second");
    app.update();
    app.update();
    assert_eq!(player(&app, second).health, STARTING_HEALTH - 10.0);
    assert_eq!(bolts(&mut app), 1);
    tick(&mut app, BOLT_TICKS + 2);
    assert_eq!(bolts(&mut app), 0);
}

#[test]
fn a_killed_player_respawns_and_nobody_gets_the_kill() {
    let mut app = setup(true);
    let [(first, mut boss, _), (second, _, _)] = solo(&mut app);
    op(&mut app, "First");
    record::<PlayerDied>(&mut app);
    let now = app.world().resource::<Server>().current_tick();
    let mut victim = app.world_mut().get_mut::<Player>(second).unwrap();
    victim.attackers.push((first, now));
    command(&mut boss, "kill Second");
    tick(&mut app, 2);
    let died = recorded::<PlayerDied>(&app);
    assert_eq!(died.len(), 1);
    assert_eq!((died[0].victim, died[0].killer), (second, None));
    assert!(!died[0].final_kill);
    assert!(matches!(player(&app, second).life, Life::Respawning(_)));

    // The dead and those in the lobby are left alone.
    hush([&mut boss]);
    command(&mut boss, "kill Second");
    let (_, _lobby) = connect(&mut app, "Third");
    command(&mut boss, "smite Third");
    command(&mut boss, "smite Nobody");
    tick(&mut app, 2);
    assert_eq!(recorded::<PlayerDied>(&app).len(), 1);
    assert_eq!(bolts(&mut app), 0);
    let lines = said(&mut boss);
    for line in [
        "Second is not alive in a match.",
        "Third is not alive in a match.",
        "Nobody is not online.",
    ] {
        assert!(lines.iter().any(|l| l.contains(line)), "{lines:?}");
    }
}
