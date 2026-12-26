use super::Sites;
use crate::config::TimelineStep;
use crate::game::support::*;

fn lying(app: &mut App, kind: ItemKind, at: DVec3) -> i32 {
    let world = app.world_mut();
    let mut drops = world.query::<(&drops::Drop, &Position, &valence::entity::item::Stack)>();
    drops
        .iter(world)
        .filter(|(_, position, stack)| stack.0.item == kind && position.0.distance(at) < 1.0)
        .map(|(.., stack)| i32::from(stack.0.count))
        .sum()
}

#[test]
fn the_timeline_raises_tiers_and_piles_stop_at_their_limit() {
    let mut app = setup(true);
    let [_, _] = solo(&mut app);
    let id = match_of(&app, Mode::Solo);
    let site = round(&app, Mode::Solo).map.generators[0];
    let interval = |app: &App| {
        let sites = app.world().get::<Sites>(id).unwrap();
        let found = sites.list.iter().find(|s| s.pos == site.pos).unwrap();
        (found.tier, found.next)
    };
    assert_eq!(interval(&app).0, 1);
    let step = match site.item {
        ItemKind::Diamond => TimelineStep::DiamondThree,
        _ => TimelineStep::EmeraldThree,
    };
    app.world_mut()
        .send_event(signals::TimelineReached { id, step });
    tick(&mut app, 1);
    assert_eq!(interval(&app).0, 3);
    let rates = app.world().resource::<Gameplay>().generators.clone();
    let (ticks, limit) = match site.item {
        ItemKind::Diamond => (rates.diamond_three_ticks, rates.diamond_limit),
        _ => (rates.emerald_three_ticks, rates.emerald_limit),
    };
    tick(&mut app, ticks * (i64::from(limit) + 2));
    let at = arena::feet(site.pos);
    assert_eq!(lying(&mut app, site.item, at), i32::from(limit));
}

#[test]
fn a_better_forge_is_faster_and_the_emerald_forge_makes_emeralds() {
    let mut app = setup(true);
    let [(first, _, base), _] = solo(&mut app);
    let id = match_of(&app, Mode::Solo);
    let team = player(&app, first).team.unwrap();
    let iron = |app: &App| {
        let sites = app.world().get::<Sites>(id).unwrap();
        sites
            .list
            .iter()
            .filter(|site| site.team == Some(team))
            .map(|site| site.item)
            .collect::<Vec<_>>()
    };
    assert_eq!(iron(&app).len(), 2);
    app.world_mut().get_mut::<Match>(id).unwrap().teams[team]
        .upgrades
        .forge = 3;
    let rates = app.world().resource::<Gameplay>().generators.clone();
    let at = arena::feet(base.forge);
    let before = lying(&mut app, ItemKind::IronIngot, at);
    tick(&mut app, 100);
    // Twice as fast: an ingot every 10 ticks.
    let made = lying(&mut app, ItemKind::IronIngot, at) - before;
    assert!((9..=11).contains(&made), "{made}");
    assert_eq!(iron(&app).len(), 3);
    tick(&mut app, rates.forge_emerald_ticks);
    assert!(lying(&mut app, ItemKind::Emerald, at) >= 1);
}

#[test]
fn a_base_without_players_makes_resources_too() {
    let mut app = setup(true);
    let [(_, _, one), (_, _, two)] = solo(&mut app);
    let game = round(&app, Mode::Solo);
    let empty = game
        .map
        .bases
        .iter()
        .find(|base| base.index != one.index && base.index != two.index);
    let empty = empty.unwrap().clone();
    assert!(game.teams[empty.index].eliminated);
    tick(&mut app, 100);
    let at = arena::feet(empty.forge);
    let made = lying(&mut app, ItemKind::IronIngot, at);
    assert!(made >= 5, "{made}");
    assert!(lying(&mut app, ItemKind::GoldIngot, at) >= 1);
}

#[test]
fn a_new_item_falls_and_waits_before_it_can_be_taken() {
    let mut app = setup(true);
    let [(first, _client, base), _] = solo(&mut app);
    record::<signals::ItemPickedUp>(&mut app);
    let at = arena::feet(base.forge);
    move_player(&mut app, first, at);
    // Take what lies there, then watch the next ones.
    tick(&mut app, 30);
    let mut seen = 0;
    for _ in 0..60 {
        app.update();
        let now = app.world().resource::<Server>().current_tick();
        let world = app.world_mut();
        let mut drops = world.query_filtered::<(&drops::Drop, &drops::Loose), Without<Despawned>>();
        for (drop, loose) in drops
            .iter(world)
            .filter(|(drop, _)| drop.site == Some(base.forge))
        {
            seen += 1;
            assert!(loose.position.distance(at) < 1.0);
            // One that is ready was taken in the tick before.
            assert!(drop.ready >= now, "{} at {now}", drop.ready);
        }
    }
    assert!(seen > 10, "{seen}");
    assert!(recorded::<signals::ItemPickedUp>(&app).len() >= 2);
}
