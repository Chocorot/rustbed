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

#[test]
fn an_ender_chest_waits_for_its_owner() {
    use crate::game::chests::{Chest, Owner};
    use crate::game::matches::MatchScoped;

    let mut app = setup(true);
    let [(_, _keep, _), (second, _, _)] = solo(&mut app);
    let id = match_of(&app, Mode::Solo);
    let owner = Owner::Player(second);
    let slots = vec![ItemStack::new(ItemKind::Emerald, 2, None)];
    let chest = (Chest { owner, slots }, MatchScoped(id));
    let chest = app.world_mut().spawn(chest).id();
    disconnect(&mut app, second);
    tick(&mut app, 40);
    let (again, _client) = connect(&mut app, "Second");
    tick(&mut app, 10);
    let chest = app.world().get::<Chest>(chest).expect("it is kept");
    assert_eq!(chest.owner, Owner::Player(again));
    assert_eq!(chest.slots[0].count, 2);
}

#[test]
fn all_resources_of_a_leaver_are_dropped() {
    let mut app = setup(true);
    let [(_, _keep, _), (second, _, _)] = solo(&mut app);
    move_player(&mut app, second, DVec3::new(0.5, 65.0, 9.5));
    for slot in 9..12 {
        give(&mut app, second, slot, ItemKind::IronIngot, 50);
    }
    disconnect(&mut app, second);
    let world = app.world_mut();
    let mut drops = world.query::<(&drops::Drop, &valence::entity::item::Stack)>();
    let dropped = drops.iter(world).filter(|(drop, _)| drop.site.is_none());
    let lying: i32 = dropped.map(|(_, stack)| i32::from(stack.0.count)).sum();
    assert_eq!(lying, 150);
}

#[test]
fn the_lobby_is_no_way_out_of_a_fight_but_there_is_a_way_back() {
    use crate::game::chests::{Chest, Owner};
    use crate::game::matches::MatchScoped;

    for leave in ["lobby", "leave"] {
        let mut app = setup(true);
        let [(first, _keep, _), (second, mut client, base)] = solo(&mut app);
        record::<signals::PlayerDied>(&mut app);
        let id = match_of(&app, Mode::Solo);
        let owner = Owner::Player(second);
        let slots = vec![ItemStack::new(ItemKind::Emerald, 2, None)];
        let chest = (Chest { owner, slots }, MatchScoped(id));
        let chest = app.world_mut().spawn(chest).id();
        give(&mut app, second, 20, ItemKind::Diamond, 3);
        let now = app.world().resource::<Server>().current_tick();
        let mut state = app.world_mut().get_mut::<Player>(second).unwrap();
        state.attackers.push((first, now));
        client.clear_received();

        command(&mut client, leave);
        tick(&mut app, 10);
        let died = recorded::<signals::PlayerDied>(&app);
        assert_eq!(died.len(), 1);
        assert_eq!((died[0].killer, died[0].final_kill), (Some(first), false));
        let loot = app.world().get::<Inventory>(first).unwrap();
        assert!(loot
            .slots()
            .any(|s| s.item == ItemKind::Diamond && s.count == 3));
        assert_eq!(player(&app, second).life, Life::Lobby);
        assert!(round(&app, Mode::Solo).playing());
        let told = said(&mut client);
        assert!(told.iter().any(|line| line.contains("/rejoin")), "{told:?}");
        assert!(!told.iter().any(|line| line.contains("Respawning in")));

        command(&mut client, "rejoin");
        tick(&mut app, 3);
        assert_eq!(player(&app, second).match_id, Some(id));
        assert!(matches!(player(&app, second).life, Life::Respawning(_)));
        assert!(app.world().get::<Chest>(chest).is_some());
        tick(&mut app, RESPAWN_DELAY + 2);
        assert_eq!(player(&app, second).life, Life::Alive);
        let feet = app.world().get::<Position>(second).unwrap().0;
        assert_eq!(feet, DVec3::from(base.spawn));
        assert_eq!(round(&app, Mode::Solo).roster.len(), 2);
        assert_eq!(recorded::<signals::PlayerDied>(&app).len(), 1);
    }
}

#[test]
fn leaving_without_a_bed_in_a_fight_is_a_final_kill() {
    let mut app = setup(true);
    let [(first, _keep, _), (second, mut client, base)] = solo(&mut app);
    record::<signals::PlayerDied>(&mut app);
    let id = match_of(&app, Mode::Solo);
    app.world_mut().get_mut::<Match>(id).unwrap().teams[base.index].bed = false;
    let now = app.world().resource::<Server>().current_tick();
    let mut state = app.world_mut().get_mut::<Player>(second).unwrap();
    state.attackers.push((first, now));
    command(&mut client, "lobby");
    tick(&mut app, 5);
    let died = &recorded::<signals::PlayerDied>(&app)[0];
    assert_eq!((died.killer, died.final_kill), (Some(first), true));
    assert!(!round(&app, Mode::Solo).playing());
    command(&mut client, "rejoin");
    tick(&mut app, 5);
    assert_eq!(player(&app, second).life, Life::Lobby);
}

#[test]
fn another_match_gives_up_the_place_in_the_last() {
    let mut app = setup(true);
    let [(_, _keep, _), (_, mut client, _)] = solo(&mut app);
    let id = match_of(&app, Mode::Solo);
    command(&mut client, "lobby");
    tick(&mut app, 5);
    queue(&mut client, Mode::Doubles);
    tick(&mut app, 5);
    let away = |app: &App| app.world().get::<Match>(id).unwrap().away.len();
    assert_eq!(away(&app), 1, "waiting for another match keeps it");
    let (_, mut third) = connect(&mut app, "Third");
    queue(&mut third, Mode::Doubles);
    tick(&mut app, START_DELAY + 5);
    assert_eq!(away(&app), 0);
    assert!(!app.world().get::<Match>(id).unwrap().playing());
}
