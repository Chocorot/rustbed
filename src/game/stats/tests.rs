use super::{Outcome, Profile, Standings};
use crate::config::{Rewards, Texts};
use crate::game::records::Tally;
use crate::game::support::*;

fn profile(app: &App, player: Entity) -> Option<&Profile> {
    app.world().get::<Profile>(player)
}

#[test]
fn matches_add_up_to_levels_titles_and_challenges() {
    let mut mine = Profile::default();
    let tally = Tally {
        kills: 8,
        final_kills: 2,
        beds: 2,
        ..Tally::default()
    };
    let (texts, rewards) = (Texts::default(), Rewards::default());
    let settle = |mine: &mut Profile| {
        let news = mine.settle(&rewards, "solo", &tally, Outcome::Win, 600, 5);
        let lines: Vec<_> = news.iter().map(|news| news.text(&texts)).collect();
        lines.join("\n")
    };
    let lines = settle(&mut mine);
    assert!(lines.contains("First win of the day"), "{lines}");
    assert!(lines.contains("Get 10 kills"), "{lines}");
    assert!(lines.contains("LEVEL UP"), "{lines}");
    assert!(lines.contains("Title unlocked: §7Rookie"), "{lines}");
    assert_eq!((mine.total.wins, mine.total.streak), (1, 1));
    assert_eq!(mine.modes["solo"].beds, 2);
    let lines = settle(&mut mine);
    assert!(!lines.contains("First win"), "once a day: {lines}");
    mine.settle(&rewards, "solo", &tally, Outcome::Loss, 600, 6);
    assert_eq!((mine.total.streak, mine.total.best_streak), (0, 2));

    mine.title = Some("legend".into());
    assert!(mine.title(&rewards).is_none(), "not unlocked");
}

#[test]
fn progress_from_before_the_challenges_had_ids_is_kept() {
    let old = r#"{"xp": 700, "title": "rookie", "games": 3,
        "modes": {"Solo": {"wins": 4}, "4v4": {"wins": 2}},
        "daily": {"day": 5, "progress": [0, 7, 1]}}"#;
    let mut profile: Profile = serde_json::from_str(old).unwrap();
    let rewards = Rewards::default();
    assert_eq!(profile.title(&rewards).unwrap().shown, "§7Rookie");
    assert_eq!(profile.daily.counts["kills"], 7);
    assert_eq!(
        (profile.modes["solo"].wins, profile.modes["4v4"].wins),
        (4, 2)
    );
    let tally = Tally {
        kills: 2,
        final_kills: 1,
        ..Tally::default()
    };
    // A loss without a minute played: 2 kills, 1 final kill and the challenge.
    profile.settle(&rewards, "solo", &tally, Outcome::Loss, 0, 5);
    assert_eq!(profile.xp, 700 + 10 + 20 + 150);
    let saved = serde_json::to_string(&profile).unwrap();
    assert_eq!(serde_json::from_str::<Profile>(&saved).unwrap(), profile);
}

fn play(app: &mut App, first: &mut MockClientHelper, second: &mut MockClientHelper) {
    leaving_is_final(app);
    queue(first, Mode::Solo);
    queue(second, Mode::Solo);
    tick(app, START_DELAY + 5);
    command(second, "lobby");
    tick(app, 3);
}

#[test]
fn a_profile_is_still_there_after_a_restart() {
    let folder = Folder::new("restart");
    let mut app = hosted(&folder);
    let (first, mut a) = connect(&mut app, "First");
    let (second, mut b) = connect(&mut app, "Second");
    tick_until(&mut app, |app| {
        profile(app, first).is_some() && profile(app, second).is_some()
    });
    play(&mut app, &mut a, &mut b);
    assert_eq!(profile(&app, first).unwrap().total.wins, 1);
    assert_eq!(profile(&app, second).unwrap().total.losses, 1);
    let uuid = app.world().get::<UniqueId>(first).unwrap().0;
    app.world().resource::<crate::server::Saver>().flush();
    drop(app);

    let mut app = hosted(&folder);
    tick_until(&mut app, |app| {
        app.world().resource::<Standings>().0.contains_key(&uuid)
    });
    let (mock, _client) = testing::create_mock_client("First");
    let again = app.world_mut().spawn(mock).id();
    app.world_mut().entity_mut(again).insert(UniqueId(uuid));
    tick_until(&mut app, |app| profile(app, again).is_some());
    assert_eq!(profile(&app, again).unwrap().total.wins, 1);
    assert_eq!(profile(&app, again).unwrap().maps_played["eight"], 1);
}

#[test]
fn a_damaged_profile_is_kept_and_a_newer_one_is_not_written() {
    let folder = Folder::new("damaged");
    let players = folder.0.join("data/players");
    std::fs::create_dir_all(&players).unwrap();
    let (damaged, newer) = (Uuid::from_u128(11), Uuid::from_u128(12));
    let file = |uuid: Uuid| players.join(format!("{uuid}.json"));
    std::fs::write(file(damaged), "{ not json").unwrap();
    let future = r#"{"version":99,"wins":3,"something_new":true}"#;
    std::fs::write(file(newer), future).unwrap();

    let mut app = hosted(&folder);
    let [a, b] = [("First", damaged), ("Second", newer)].map(|(name, uuid)| {
        let (mock, client) = testing::create_mock_client(name);
        let entity = app.world_mut().spawn(mock).id();
        app.world_mut().entity_mut(entity).insert(UniqueId(uuid));
        (entity, client)
    });
    let ((first, mut a), (second, mut b)) = (a, b);
    tick_until(&mut app, |app| {
        profile(app, first).is_some() && profile(app, second).is_some()
    });
    play(&mut app, &mut a, &mut b);
    app.world().resource::<crate::server::Saver>().flush();
    assert_eq!(std::fs::read_to_string(file(newer)).unwrap(), future);
    let aside = std::fs::read_dir(&players)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.contains(".damaged-"))
        .count();
    assert_eq!(aside, 1);
}

#[test]
fn stats_opens_a_window_that_gives_nothing_away() {
    let mut app = setup(true);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 3);
    command(&mut client, "stats");
    tick(&mut app, 3);
    let open = app.world().get::<OpenInventory>(first).expect("a window");
    let menu = open.entity;
    assert!(app.world().get::<Inventory>(menu).unwrap().readonly);
    app.world_mut().entity_mut(first).remove::<OpenInventory>();
    tick(&mut app, 3);
    assert!(app.world().get_entity(menu).is_none(), "the window stays");
}

#[test]
fn the_boards_show_the_best_and_a_player_can_be_forgotten() {
    use crate::game::commands::{ConsoleCommand, Sender};
    use crate::game::hologram::Hologram;

    let folder = Folder::new("boards");
    let mut app = hosted(&folder);
    let (first, mut a) = connect(&mut app, "First");
    let (second, mut b) = connect(&mut app, "Second");
    tick_until(&mut app, |app| {
        profile(app, first).is_some() && profile(app, second).is_some()
    });
    play(&mut app, &mut a, &mut b);
    tick(&mut app, 105);
    let top = |app: &mut App| {
        let mut boards = app.world_mut().query::<&Hologram>();
        boards
            .iter(app.world())
            .any(|board| board.lines.iter().any(|l| l == "§e1. §7First §8- §a1"))
    };
    assert!(top(&mut app));

    let uuid = app.world().get::<UniqueId>(first).unwrap().0;
    let file = folder.0.join(format!("data/players/{uuid}.json"));
    a.clear_received();
    app.world_mut().entity_mut(first).insert(Despawned);
    tick(&mut app, 3);
    app.world().resource::<crate::server::Saver>().flush();
    assert!(file.exists());
    app.world_mut().send_event(ConsoleCommand {
        sender: Sender::Console,
        text: "forget first".into(),
    });
    tick(&mut app, 105);
    assert!(!file.exists());
    assert!(!top(&mut app));
    assert!(!app.world().resource::<Standings>().0.contains_key(&uuid));
}

#[test]
fn staying_away_is_a_loss_once_the_seat_is_gone() {
    let folder = Folder::new("absent");
    let mut app = hosted(&folder);
    app.world_mut()
        .resource_mut::<Gameplay>()
        .rounds
        .rejoin_ticks = 40;
    let (first, mut a) = connect(&mut app, "First");
    let (second, mut b) = connect(&mut app, "Second");
    tick_until(&mut app, |app| {
        profile(app, first).is_some() && profile(app, second).is_some()
    });
    queue(&mut a, Mode::Solo);
    queue(&mut b, Mode::Solo);
    tick(&mut app, START_DELAY + 5);
    let uuid = app.world().get::<UniqueId>(second).unwrap().0;
    app.world_mut().entity_mut(second).insert(Despawned);
    tick(&mut app, 5);
    let saved = |app: &App| {
        app.world().resource::<crate::server::Saver>().flush();
        let file = folder.0.join(format!("data/players/{uuid}.json"));
        serde_json::from_slice::<Profile>(&std::fs::read(file).unwrap()).unwrap()
    };
    assert_eq!(saved(&app).total.losses, 0);
    tick(&mut app, 45);
    assert_eq!(saved(&app).total.losses, 1);
    assert_eq!(saved(&app).maps_played["eight"], 1);
    assert_eq!(profile(&app, first).unwrap().total.wins, 1);
}
