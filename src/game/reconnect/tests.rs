use crate::game::support::*;

fn disconnect(app: &mut App, entity: Entity) {
    app.world_mut().entity_mut(entity).insert(Despawned);
    tick(app, 2);
}

#[test]
fn a_player_comes_back_to_their_seat() {
    let mut app = setup(true);
    let [(_, _keep, _), (second, _, base)] = solo(&mut app);
    record::<signals::PlayerRejoined>(&mut app);
    let id = match_of(&app, Mode::Solo);
    disconnect(&mut app, second);
    let game = round(&app, Mode::Solo);
    assert!(matches!(game.phase, Phase::Playing { .. }));
    assert_eq!((game.away.len(), game.roster.len()), (1, 1));

    let (again, _client) = connect(&mut app, "Second");
    tick(&mut app, 8);
    assert_eq!(recorded::<signals::PlayerRejoined>(&app)[0].old, second);
    assert_eq!(player(&app, again).match_id, Some(id));
    assert!(matches!(player(&app, again).life, Life::Respawning(_)));
    tick(&mut app, RESPAWN_DELAY + 2);
    assert_eq!(player(&app, again).life, Life::Alive);
    let feet = app.world().get::<Position>(again).unwrap().0;
    assert_eq!(feet, DVec3::from(base.spawn));
    let game = round(&app, Mode::Solo);
    assert_eq!((game.away.len(), game.roster.len()), (0, 2));
}

#[test]
fn a_team_that_stays_away_is_out() {
    let mut app = setup(true);
    app.world_mut()
        .resource_mut::<Gameplay>()
        .rounds
        .rejoin_ticks = 40;
    let [(_, _keep, _), (second, _, _)] = solo(&mut app);
    disconnect(&mut app, second);
    assert!(matches!(
        round(&app, Mode::Solo).phase,
        Phase::Playing { .. }
    ));
    tick(&mut app, 45);
    assert!(matches!(
        round(&app, Mode::Solo).phase,
        Phase::Results { .. }
    ));
}

#[test]
fn gear_ender_chest_and_statistics_come_back() {
    use crate::game::chests::{Chest, Owner};
    use crate::game::items::{Armor, Gear};
    use crate::game::records::MatchLog;

    let mut app = setup(true);
    let [(_, _keep, _), (second, _, _)] = solo(&mut app);
    let id = match_of(&app, Mode::Solo);
    let mut gear = app.world_mut().get_mut::<Gear>(second).unwrap();
    (gear.armor, gear.pickaxe) = (Armor::Iron, 3);
    let mut log = app.world_mut().get_mut::<MatchLog>(id).unwrap();
    log.of_mut(second).unwrap().kills = 4;
    let owner = Owner::Player(second);
    let slots = vec![ItemStack::new(ItemKind::Emerald, 2, None)];
    let chest = app.world_mut().spawn(Chest { owner, slots }).id();
    disconnect(&mut app, second);
    let settled = |app: &App, entity| {
        let log = app.world().get::<MatchLog>(id).unwrap();
        log.of(entity).map(|tally| (tally.kills, tally.settled))
    };
    assert_eq!(settled(&app, second), Some((4, false)));

    let (again, _client) = connect(&mut app, "Second");
    tick(&mut app, 8);
    let gear = app.world().get::<Gear>(again).unwrap();
    assert_eq!((gear.armor, gear.pickaxe), (Armor::Iron, 2));
    assert_eq!(settled(&app, again), Some((4, false)));
    let chest = app.world().get::<Chest>(chest).unwrap();
    assert_eq!(chest.owner, Owner::Player(again));
    tick(&mut app, RESPAWN_DELAY + 2);
    let kinds: Vec<_> = app
        .world()
        .get::<Inventory>(again)
        .unwrap()
        .slots()
        .map(|stack| stack.item)
        .collect();
    assert!(kinds.contains(&ItemKind::IronPickaxe) && kinds.contains(&ItemKind::IronBoots));
}
