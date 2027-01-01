use valence::client::Properties;
use valence::protocol::profile::Property;

use super::TabList;
use crate::game::support::*;

fn names(app: &App, player: Entity) -> Vec<String> {
    let tab = app.world().get::<TabList>(player).unwrap();
    tab.listed().into_iter().map(|(name, _)| name).collect()
}

#[test]
fn only_those_in_the_same_world_are_listed() {
    let mut app = setup(true);
    stand_in(&mut app);
    leaving_is_final(&mut app);
    let players = ["First", "Second", "Third"].map(|name| connect(&mut app, name));
    let [(first, mut a), (second, mut b), (third, _c)] = players;
    tick(&mut app, 3);
    for player in [first, second, third] {
        assert_eq!(names(&app, player), ["First", "Second", "Third"]);
    }
    // The guides have entries that nobody sees, or clients would not draw them.
    assert_eq!(app.world().get::<TabList>(third).unwrap().len(), 3 + 6);

    queue(&mut a, Mode::Solo);
    queue(&mut b, Mode::Solo);
    tick(&mut app, START_DELAY + 5);
    assert_eq!(names(&app, first), ["First", "Second"]);
    assert_eq!(names(&app, third), ["Third"]);
    // Two players and sixteen keepers.
    assert_eq!(app.world().get::<TabList>(first).unwrap().len(), 2 + 16);
    let tab = app.world().get::<TabList>(first).unwrap();
    for (name, shown) in tab.listed() {
        let entity = if name == "First" { first } else { second };
        let team = player(&app, entity).team.unwrap();
        let color = round(&app, Mode::Solo).base(team).color.name();
        assert!(
            shown.contains(&color[..1]) && shown.contains(&name),
            "{shown}"
        );
    }

    command(&mut a, "lobby");
    tick(&mut app, RESET_DELAY + 8);
    assert_eq!(names(&app, first), ["First", "Second", "Third"]);
}

#[test]
fn skins_of_players_come_with_their_entries() {
    use valence::protocol::packets::play::PlayerListS2c;
    let mut app = setup(true);
    let (first, _a) = connect(&mut app, "First");
    let skin = Property {
        name: "textures".to_owned(),
        value: "a picture".to_owned(),
        signature: Some("signed".to_owned()),
    };
    let mut entity = app.world_mut().entity_mut(first);
    entity.insert(Properties(vec![skin.clone()]));
    let (_, mut b) = connect(&mut app, "Second");
    tick(&mut app, 2);
    let frames = b.collect_received().0;
    let lists = frames.iter().filter(|frame| frame.id == PlayerListS2c::ID);
    let found = lists
        .flat_map(|frame| {
            let list = frame.decode::<PlayerListS2c>().unwrap();
            list.entries.into_owned()
        })
        .find(|entry| entry.username == "First")
        .unwrap();
    assert_eq!(found.properties.to_vec(), [skin]);
}

/// Eight matches of sixteen. Run with
/// `cargo test --release --locked --lib -- --ignored --nocapture tick_time`.
#[test]
#[ignore = "a measurement, for release builds"]
fn tick_time_of_eight_full_matches() {
    for shown in [false, true] {
        let mut app = setup(false);
        if !shown {
            app.configure_sets(Update, crate::game::LookSet::Show.run_if(|| false));
            app.configure_sets(Update, crate::game::LookSet::Build.run_if(|| false));
        }
        let mut clients: Vec<_> = (0..8 * 16)
            .map(|number| connect(&mut app, &format!("p{number}")).1)
            .collect();
        tick(&mut app, 3);
        for client in &mut clients {
            queue(client, Mode::Fours);
        }
        tick(&mut app, 500);
        let playing = app
            .world()
            .iter_entities()
            .filter(|e| e.get::<Match>().is_some_and(Match::playing))
            .count();
        assert_eq!(playing, 8);
        let mut spent = std::time::Duration::ZERO;
        for _ in 0..600 {
            hush(&mut clients);
            let start = std::time::Instant::now();
            app.update();
            spent += start.elapsed();
        }
        println!("look and sound {shown}: {:?} a tick", spent / 600);
    }
}

#[test]
fn the_dead_stay_in_the_list_and_see_it() {
    use crate::game::combat::{Cause, Hurt};

    let mut app = setup(true);
    let [(first, _a, _), (second, _b, _)] = solo(&mut app);
    app.world_mut()
        .send_event(Hurt::lethal(second, Cause::Void));
    tick(&mut app, 3);
    assert!(matches!(player(&app, second).life, Life::Respawning(_)));
    for viewer in [first, second] {
        assert_eq!(names(&app, viewer), ["First", "Second"]);
    }
}

#[test]
fn who_is_out_for_good_is_gray_everywhere() {
    use crate::game::combat::{Cause, Hurt};
    use crate::game::teams::Teams;

    let mut app = setup(true);
    let players = ["First", "Second", "Third"].map(|name| connect(&mut app, name));
    let [(first, mut a), (second, mut b), (_, mut c)] = players;
    for client in [&mut a, &mut b, &mut c] {
        queue(client, Mode::Solo);
    }
    tick(&mut app, START_DELAY + 42);
    let team = player(&app, second).team.unwrap();
    let color = crate::game::format::color(round(&app, Mode::Solo).base(team).color);
    let shown = |app: &App| {
        let tab = app.world().get::<TabList>(first).unwrap().listed();
        tab.into_iter()
            .find(|(name, _)| name == "Second")
            .unwrap()
            .1
    };
    let above = |app: &App| {
        let teams = app.world().get::<Teams>(first).unwrap();
        teams.of("Second").unwrap().to_owned()
    };
    let kill = |app: &mut App| {
        app.world_mut()
            .send_event(Hurt::lethal(second, Cause::Void));
        tick(app, 3);
    };
    kill(&mut app);
    assert!(matches!(player(&app, second).life, Life::Respawning(_)));
    assert!(shown(&app).contains(&color), "they will be back");
    assert_ne!(above(&app), "9out");
    tick(&mut app, RESPAWN_DELAY + 80);

    let id = match_of(&app, Mode::Solo);
    app.world_mut().get_mut::<Match>(id).unwrap().teams[team].bed = false;
    hush([&mut a, &mut b]);
    kill(&mut app);
    assert_eq!(player(&app, second).life, Life::Eliminated);
    assert_eq!(shown(&app), "§7Second");
    assert_eq!(above(&app), "9out");
    // The line about it still says which team they were in.
    let lines = said(&mut a);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with(&format!("{color}Second"))),
        "{lines:?}"
    );
    chat(&mut b, "well played");
    tick(&mut app, 2);
    let lines = said(&mut b);
    let line = lines.iter().find(|l| l.contains("well played")).unwrap();
    assert!(line.contains("§7Second"), "{line}");
    assert!(!line.contains(&format!("{color}[")), "{line}");
}
