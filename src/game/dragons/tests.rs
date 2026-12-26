use super::{Dragon, LIMIT};
use crate::config::TimelineStep;
use crate::game::support::*;
use valence::protocol::packets::play::BossBarS2c;

fn dragons(app: &mut App) -> Vec<(usize, DVec3)> {
    let mut query = app
        .world_mut()
        .query_filtered::<(&Dragon, &Position), Without<Despawned>>();
    query
        .iter(app.world())
        .map(|(dragon, position)| (dragon.team, position.0))
        .collect()
}

#[test]
fn a_dragon_flies_for_each_team_left_and_goes_with_the_match() {
    let mut app = setup(true);
    leaving_is_final(&mut app);
    timeline(&mut app, &[(TimelineStep::SuddenDeath, 20)]);
    let [(first, mut client, _), _other] = solo(&mut app);
    assert_eq!(dragons(&mut app), []);
    let team = player(&app, first).team.unwrap();
    let id = match_of(&app, Mode::Solo);
    let mut game = app.world_mut().get_mut::<Match>(id).unwrap();
    game.teams[team].upgrades.dragon_buff = true;
    hush([&mut client]);

    tick(&mut app, 20 * 20);
    let flock = dragons(&mut app);
    assert_eq!(flock.len(), 3);
    assert!(flock.len() <= LIMIT);
    assert_eq!(flock.iter().filter(|(t, _)| *t == team).count(), 2);
    let frames = client.collect_received().0;
    assert!(frames.iter().any(|frame| frame.id == BossBarS2c::ID));

    tick(&mut app, 5);
    assert_ne!(dragons(&mut app), flock, "they fly");
    command(&mut client, "lobby");
    tick(&mut app, RESET_DELAY + 8);
    assert_eq!(dragons(&mut app), []);
}
