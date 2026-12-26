use super::{fit, ActionBar, Priority, ShowActionBar, Sidebar, MAX_LINE, MAX_LINES};
use crate::game::support::*;
use valence::protocol::packets::play::{GameMessageS2c, ScoreboardPlayerUpdateS2c};

fn lines(app: &App, player: Entity) -> Vec<String> {
    app.world().get::<Sidebar>(player).unwrap().lines().to_vec()
}

fn assert_fits(lines: &[String]) {
    assert!(lines.len() <= MAX_LINES, "{lines:#?}");
    for (index, line) in lines.iter().enumerate() {
        assert!(line.chars().count() <= MAX_LINE, "{line:?} is too long");
        assert!(!lines[index + 1..].contains(line), "{line:?} twice");
    }
}

fn score_updates(client: &mut MockClientHelper) -> usize {
    let frames = client.collect_received().0;
    client.clear_received();
    frames
        .iter()
        .filter(|frame| frame.id == ScoreboardPlayerUpdateS2c::ID)
        .count()
}

#[test]
fn lines_are_made_to_fit_what_clients_hold() {
    let mut wanted = vec![String::new(); 3];
    wanted.push("x".repeat(60));
    wanted.push("x".repeat(60));
    wanted.extend((0..20).map(|_| "same".to_owned()));
    let found = fit(wanted);
    assert_eq!(found.len(), MAX_LINES);
    assert_fits(&found);
}

#[test]
fn the_sidebar_follows_the_match_and_sends_only_changes() {
    let mut app = setup(true);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 3);
    assert!(lines(&app, first).iter().any(|l| l.starts_with("Level:")));
    hush([&mut client]);
    tick(&mut app, 40);
    assert_eq!(score_updates(&mut client), 0, "nothing changed");

    let mut map = crate::arena::maps().swap_remove(0);
    map.title = "Above The Clouds".into();
    let maps = app.world_mut().resource_mut::<crate::game::matches::Maps>();
    maps.into_inner().0 = vec![std::sync::Arc::new(map)];
    queue(&mut client, Mode::Solo);
    tick(&mut app, 3);
    let waiting = lines(&app, first);
    assert!(waiting.iter().any(|l| l == "Map: §aAbove The Clouds"));
    assert!(
        waiting.iter().any(|l| l == "Players: §a1/8"),
        "{waiting:#?}"
    );
    let (_, mut other) = connect(&mut app, "Second");
    queue(&mut other, Mode::Solo);
    tick(&mut app, 3);
    let counting = lines(&app, first);
    assert!(counting.iter().any(|l| l.starts_with("Starting in")));

    tick(&mut app, START_DELAY);
    let playing = lines(&app, first);
    assert_fits(&playing);
    let find = |part: &str| playing.iter().filter(|l| l.contains(part)).count();
    assert_eq!(find("Diamond II in"), 1, "{playing:#?}");
    assert_eq!(find("✔"), 2);
    assert_eq!(find("✘"), 6, "teams without players are out");
    assert_eq!(find("YOU"), 1);
    assert_eq!(find("Final: "), 1, "eight teams share one line");

    hush([&mut client]);
    tick(&mut app, 40);
    // Only the line with the time moves.
    assert!(score_updates(&mut client) <= 2 * 3);
}

#[test]
fn a_lesser_line_does_not_replace_a_greater_one() {
    let mut app = setup(true);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 3);
    hush([&mut client]);
    for (priority, text) in [
        (Priority::Target, "target"),
        (Priority::Pickup, "pickup"),
        (Priority::Alert, "alert"),
    ] {
        app.world_mut().send_event(ShowActionBar {
            player: first,
            priority,
            text: text.into(),
            ticks: 20,
        });
        app.update();
    }
    let frames = client.collect_received().0;
    let shown: Vec<_> = frames
        .iter()
        .filter(|frame| frame.id == GameMessageS2c::ID)
        .map(|frame| frame.decode::<GameMessageS2c>().unwrap())
        .filter(|packet| packet.overlay)
        .map(|packet| packet.chat.to_legacy_lossy())
        .collect();
    assert_eq!(shown, ["target", "alert"]);
    assert!(app.world().get::<ActionBar>(first).is_some());
}
