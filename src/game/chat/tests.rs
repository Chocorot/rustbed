use super::{death_line, toned, Guard};
use crate::config::{Chat, Texts};
use crate::game::combat::Cause;
use crate::game::support::*;

fn heard_line(client: &mut MockClientHelper, part: &str) -> bool {
    said(client).iter().any(|line| line.contains(part))
}

#[test]
fn fast_and_repeated_messages_are_refused() {
    let (mut guard, rules) = (Guard::default(), Chat::default());
    assert!(guard.allow(&rules, "a", 1000).is_ok());
    assert!(guard.allow(&rules, "a", 1001).is_err(), "the same again");
    assert!(guard.allow(&rules, "b", 1001).is_ok());
    assert!(guard.allow(&rules, "c", 1001).is_ok());
    assert!(guard.allow(&rules, "d", 1001).is_err(), "too quickly");
    assert!(guard.allow(&rules, "d", 1021).is_ok());
    assert!(guard.allow(&rules, "a", 1200).is_ok());
}

#[test]
fn every_death_has_something_to_say() {
    let texts = Texts::default();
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
            let blamed = death_line(&texts, cause, "Vic", Some("Kit"), pick);
            assert!(blamed.contains("Vic") && blamed.contains("Kit"), "{blamed}");
            let alone = death_line(&texts, cause, "Vic", None, pick);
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
    assert!(heard_line(&mut client, "FINAL KILL!"));
}

#[test]
fn a_queue_says_who_joined_and_when_it_starts_and_no_more() {
    let mut app = setup(true);
    let (_, mut first) = connect(&mut app, "First");
    let (_, mut second) = connect(&mut app, "Second");
    tick(&mut app, 3);
    assert!(!heard_line(&mut second, "Welcome"));
    hush([&mut first]);

    queue(&mut first, Mode::Solo);
    tick(&mut app, 2);
    assert_eq!(said(&mut first), ["§7First §ehas joined (§b1§e/§b8§e)!"]);
    queue(&mut second, Mode::Solo);
    tick(&mut app, START_DELAY + 5);
    let seconds = START_DELAY / 20;
    let told = [
        "§7Second §ehas joined (§b2§e/§b8§e)!".to_owned(),
        format!("§eThe game starts in §c{seconds} §eseconds!"),
    ];
    assert_eq!(said(&mut first), told);
    assert_eq!(said(&mut second), told);
}

#[test]
fn a_private_message_reaches_one_player_who_can_answer() {
    let mut app = setup(true);
    let [(_, mut a), (second, mut b), (_, mut c)] =
        ["First", "Second", "Third"].map(|name| connect(&mut app, name));
    tick(&mut app, 2);
    hush([&mut a, &mut b, &mut c]);
    command(&mut b, "r too early");
    tick(&mut app, 1);
    command(&mut a, "msg second hello you");
    tick(&mut app, 1);
    let lines = said(&mut b);
    assert!(
        lines.contains(&"§cNobody has written to you yet.".into()),
        "{lines:?}"
    );
    let from = |line: &String| line.starts_with("§dFrom ") && line.ends_with("§fhello you");
    assert!(lines.iter().any(from), "{lines:?}");
    assert!(heard_line(&mut a, "§dTo "));
    command(&mut b, "r and you");
    command(&mut c, "w Third me");
    command(&mut c, "tell Nobody hello");
    tick(&mut app, 1);
    assert!(heard_line(&mut a, "and you"));
    assert_eq!(
        said(&mut c),
        ["§cYou cannot write to yourself.", "§cNobody is not online."]
    );
    app.world_mut().entity_mut(second).insert(Despawned);
    tick(&mut app, 2);
    hush([&mut a]);
    command(&mut a, "r still there");
    tick(&mut app, 1);
    assert!(heard_line(&mut a, "§cThey are not online any more."));
}

#[test]
fn answers_without_a_color_are_gray() {
    assert_eq!(toned("Kicked Bo."), "§7Kicked Bo.");
    assert_eq!(toned("§cNo.\n\nbut §ayes"), "§cNo.\n\n§7but §ayes");
}
