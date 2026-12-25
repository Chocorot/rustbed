use super::{death_line, Guard};
use crate::game::combat::Cause;
use crate::game::support::*;

fn heard_line(client: &mut MockClientHelper, part: &str) -> bool {
    said(client).iter().any(|line| line.contains(part))
}

#[test]
fn fast_and_repeated_messages_are_refused() {
    let mut guard = Guard::default();
    assert!(guard.allow("a", 1000).is_ok());
    assert!(guard.allow("a", 1001).is_err(), "the same again");
    assert!(guard.allow("b", 1001).is_ok());
    assert!(guard.allow("c", 1001).is_ok());
    assert!(guard.allow("d", 1001).is_err(), "too quickly");
    assert!(guard.allow("d", 1021).is_ok());
    assert!(guard.allow("a", 1200).is_ok());
}

#[test]
fn every_death_has_something_to_say() {
    for cause in [
        Cause::Melee,
        Cause::Fall,
        Cause::Void,
        Cause::Projectile,
        Cause::Mob,
        Cause::Explosion,
        Cause::Fire,
    ] {
        for pick in 0..12 {
            let blamed = death_line(cause, "Vic", Some("Kit"), pick);
            assert!(blamed.contains("Vic") && blamed.contains("Kit"), "{blamed}");
            let alone = death_line(cause, "Vic", None, pick);
            assert!(!alone.contains('{'), "{alone}");
        }
    }
}

#[test]
fn a_team_talks_among_itself_unless_it_shouts() {
    let mut app = setup(true);
    let players = ["Aa", "Bb", "Cc", "Dd"].map(|name| connect(&mut app, name));
    let (_, mut outside) = connect(&mut app, "Outside");
    let mut players = players.map(|(entity, mut client)| {
        queue(&mut client, Mode::Doubles);
        (entity, client)
    });
    tick(&mut app, START_DELAY + 42);
    let teams = players
        .each_ref()
        .map(|(entity, _)| player(&app, *entity).team.unwrap());
    hush(players.iter_mut().map(|(_, client)| client));
    hush([&mut outside]);

    chat(&mut players[0].1, "secret §c plan");
    tick(&mut app, 2);
    for (index, (_, client)) in players.iter_mut().enumerate() {
        let lines = said(client);
        let got = lines.iter().any(|line| line.contains("secret plan"));
        assert_eq!(got, teams[index] == teams[0], "{index}: {lines:?}");
    }
    assert!(!heard_line(&mut outside, "secret"));

    command(&mut players[0].1, "shout over here");
    tick(&mut app, 2);
    for (_, client) in &mut players {
        assert!(heard_line(client, "[SHOUT] "));
    }
    command(&mut players[0].1, "shout again");
    tick(&mut app, 2);
    assert!(heard_line(&mut players[0].1, "before you shout again"));

    chat(&mut outside, "lobby talk");
    tick(&mut app, 2);
    assert!(heard_line(&mut outside, "lobby talk"));
    assert!(!heard_line(&mut players[1].1, "lobby talk"));
}

#[test]
fn a_last_death_is_called_a_final_kill() {
    let mut app = setup(true);
    let [(first, mut client, _), (_, mut other, _)] = solo(&mut app);
    let team = player(&app, first).team.unwrap();
    let id = match_of(&app, Mode::Solo);
    app.world_mut().get_mut::<Match>(id).unwrap().teams[team].bed = false;
    drop_into_void(&mut app, first);
    tick(&mut app, 3);
    let lines = said(&mut other);
    assert!(lines.iter().any(|l| l.contains("FINAL KILL!")), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.contains("▬")),
        "a summary: {lines:?}"
    );
    assert!(heard_line(&mut client, "Your bed is gone"));
}
