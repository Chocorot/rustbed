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
