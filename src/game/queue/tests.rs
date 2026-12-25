use crate::game::support::*;

#[test]
fn lobby_countdown_stops_when_a_player_switches_queues_or_disconnects() {
    let mut app = setup(true);
    let (_, mut first_client) = connect(&mut app, "First");
    let (second, mut second_client) = connect(&mut app, "Second");
    queue(&mut first_client, Mode::Solo);
    queue(&mut second_client, Mode::Solo);
    app.update();
    assert!(matches!(round(&app, Mode::Solo).phase, Phase::Countdown(_)));
    queue(&mut second_client, Mode::Doubles);
    app.update();
    assert_eq!(round(&app, Mode::Solo).phase, Phase::Waiting);
    assert_eq!(round(&app, Mode::Doubles).roster.len(), 1);
    queue(&mut second_client, Mode::Solo);
    app.update();
    assert!(matches!(round(&app, Mode::Solo).phase, Phase::Countdown(_)));
    app.world_mut().entity_mut(second).insert(Despawned);
    app.update();
    assert_eq!(round(&app, Mode::Solo).phase, Phase::Waiting);
}
