use super::{month_file, read_records, scrub, summary, Record, RecordPlayer};
use crate::game::support::*;

fn record(time: u64, winner: &str, names: [&str; 2]) -> Record {
    let player = |(name, team): (&str, &str)| RecordPlayer {
        uuid: Uuid::from_u128(name.len() as u128),
        name: name.into(),
        team: team.into(),
        ..Default::default()
    };
    Record {
        version: 1,
        time,
        map: "Lighthouse".into(),
        mode: "Solo".into(),
        seconds: 600,
        players: names.into_iter().zip(["Red", "Blue"]).map(player).collect(),
        winner: Some(winner.into()),
        purchases: [("wool".to_owned(), 3)].into(),
        peak_online: 7,
        ..Default::default()
    }
}

fn write(folder: &Folder, records: &[Record]) {
    for record in records {
        let path = month_file(&folder.0, record.time);
        let mut text = std::fs::read_to_string(&path).unwrap_or_default();
        text += &serde_json::to_string(record).unwrap();
        text += "\nnot a record\n";
        std::fs::write(path, text).unwrap();
    }
}

#[test]
fn a_report_covers_the_asked_days_and_a_player_can_be_forgotten() {
    let folder = Folder::new("report");
    let day = 86_400;
    let now = 1_000 * day;
    let records = [
        record(now - 90 * day, "Red", ["Old", "Older"]),
        record(now - day, "Red", ["Ann", "Bobby"]),
        record(now - day, "Blue", ["Ann", "Bobby"]),
    ];
    write(&folder, &records);
    let found = read_records(&folder.0, 30, now);
    assert_eq!(found.len(), 2);
    let lines = summary(&found, 30).join("\n");
    for part in [
        "2 matches",
        "Lighthouse 2",
        "wool 6",
        "Red 50%",
        "Peak players online: 7",
    ] {
        assert!(lines.contains(part), "{part}: {lines}");
    }

    let ids = scrub(&folder.0, "ann", None).unwrap();
    assert_eq!(ids, [Uuid::from_u128(3)]);
    let found = read_records(&folder.0, 30, now);
    assert_eq!(found[0].players[0].name, "forgotten");
    assert_eq!(found[0].players[1].name, "Bobby");
}

#[test]
fn a_finished_match_leaves_one_line() {
    let folder = Folder::new("record");
    let mut app = hosted(&folder);
    leaving_is_final(&mut app);
    let players = ["First", "Second"].map(|name| connect(&mut app, name));
    let [(_, mut first), (_, mut second)] = players;
    tick(&mut app, 3);
    queue(&mut first, Mode::Solo);
    queue(&mut second, Mode::Solo);
    tick(&mut app, START_DELAY + 5);
    command(&mut second, "lobby");
    tick(&mut app, 3);
    app.world().resource::<crate::server::Saver>().flush();
    let found = read_records(&folder.0.join("data/matches"), 1, super::format::now());
    let [record] = &found[..] else {
        panic!("one record: {found:?}");
    };
    assert_eq!(record.mode, "Solo");
    assert_eq!(record.end, "last_team");
    assert!(record.winner.is_some());
    assert_eq!(record.players.len(), 2);
}

#[test]
fn a_match_with_one_team_goes_on_and_counts_for_nobody() {
    let folder = Folder::new("alone");
    let mut app = hosted(&folder);
    leaving_is_final(&mut app);
    crate::game::support::record::<signals::MatchEnded>(&mut app);
    let (first, mut client) = connect(&mut app, "First");
    tick(&mut app, 3);
    queue(&mut client, Mode::Solo);
    tick(&mut app, 3);
    let id = match_of(&app, Mode::Solo);
    let now = app.world().resource::<Server>().current_tick();
    let mut game = app.world_mut().get_mut::<Match>(id).unwrap();
    assert!(game.force_start(now));
    tick(&mut app, 60);
    assert!(round(&app, Mode::Solo).playing());
    assert!(recorded::<signals::MatchEnded>(&app).is_empty());

    command(&mut client, "lobby");
    tick(&mut app, 3);
    assert_eq!(recorded::<signals::MatchEnded>(&app).len(), 1);
    app.world().resource::<crate::server::Saver>().flush();
    let found = read_records(&folder.0.join("data/matches"), 1, super::format::now());
    assert!(found.is_empty(), "{found:?}");
    let profile = app.world().get::<crate::game::stats::Profile>(first);
    assert_eq!(profile.unwrap().xp, 0);
}
