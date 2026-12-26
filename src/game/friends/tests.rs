use super::{Book, Friends};
use crate::game::commands::{ConsoleCommand, Sender};
use crate::game::support::*;

fn told(client: &mut MockClientHelper, text: &str) -> bool {
    said(client).iter().any(|line| line.contains(text))
}

fn uuid(app: &App, player: Entity) -> Uuid {
    app.world().get::<UniqueId>(player).unwrap().0
}

fn are(app: &App, one: Uuid, other: Uuid) -> bool {
    let friends = app.world().resource::<Friends>();
    assert_eq!(friends.are(one, other), friends.are(other, one));
    friends.are(one, other)
}

fn quit(app: &mut App, player: Entity) {
    app.world_mut().entity_mut(player).insert(Despawned);
    tick(app, 3);
}

/// Connects the player of an ID, as after a restart.
fn come_back(app: &mut App, name: &str, id: Uuid) -> (Entity, MockClientHelper) {
    let (mock, client) = testing::create_mock_client(name);
    let entity = app.world_mut().spawn(mock).id();
    app.world_mut().entity_mut(entity).insert(UniqueId(id));
    tick(app, 3);
    (entity, client)
}

#[test]
fn friends_ask_accept_and_part() {
    let mut app = setup(true);
    let [(first, mut a), (second, mut b), (third, mut c)] =
        ["First", "Second", "Third"].map(|name| connect(&mut app, name));
    tick(&mut app, 2);
    hush([&mut a, &mut b, &mut c]);
    let [one, two, three] = [first, second, third].map(|player| uuid(&app, player));
    command(&mut a, "f second");
    command(&mut a, "friend add Third");
    tick(&mut app, 1);
    assert!(told(&mut b, "[ACCEPT]"));
    assert!(!are(&app, one, two));
    command(&mut b, "f accept First");
    command(&mut c, "f deny First");
    tick(&mut app, 1);
    assert!(are(&app, one, two) && !are(&app, one, three));
    assert!(told(&mut a, "Second §aare friends now"));
    command(&mut a, "f Third");
    tick(&mut app, 1);
    assert!(told(&mut a, "§cYou asked Third a moment ago."));
    // Asking back is the same as accepting, but not after a denial.
    command(&mut c, "f First");
    tick(&mut app, 1);
    assert!(!are(&app, one, three));
    command(&mut a, "f First");
    command(&mut a, "f Second");
    command(&mut a, "f Nobody");
    tick(&mut app, 1);
    let lines = said(&mut a);
    for text in [
        "§cYou cannot be your own friend.",
        "§cSecond is your friend already.",
        "§cNobody is not online.",
    ] {
        assert!(lines.iter().any(|line| line == text), "{lines:?}");
    }
    command(&mut a, "f accept Third");
    tick(&mut app, 1);
    assert!(are(&app, one, three));
    command(&mut b, "f remove first");
    tick(&mut app, 1);
    assert!(!are(&app, one, two) && are(&app, one, three));
}

#[test]
fn friends_hear_who_comes_and_goes_and_see_where_they_are() {
    let mut app = setup(true);
    let [(first, mut a), (second, mut b)] = ["First", "Second"].map(|name| connect(&mut app, name));
    tick(&mut app, 2);
    let id = uuid(&app, second);
    command(&mut a, "f Second");
    tick(&mut app, 1);
    command(&mut b, "f accept");
    tick(&mut app, 1);
    assert!(are(&app, uuid(&app, first), id));
    // Both in the lobby: its own line is enough.
    hush([&mut a]);
    quit(&mut app, second);
    assert!(!told(&mut a, "Friend"));
    queue(&mut a, Mode::Solo);
    tick(&mut app, 3);
    hush([&mut a]);
    let (second, mut b) = come_back(&mut app, "Second", id);
    assert!(told(&mut a, "§aFriend §8> §7Second §ajoined"));
    hush([&mut b]);
    command(&mut b, "fl");
    tick(&mut app, 1);
    assert!(told(&mut b, "§7First §eis waiting for Solo"));
    quit(&mut app, second);
    assert!(told(&mut a, "§aFriend §8> §7Second §cleft"));
    command(&mut a, "f list");
    tick(&mut app, 1);
    assert!(told(&mut a, "§c● §7Second"));
}

#[test]
fn friends_are_still_there_after_a_restart_until_one_is_forgotten() {
    let folder = Folder::new("friends");
    let mut app = hosted(&folder);
    let [(first, mut a), (second, mut b)] = ["First", "Second"].map(|name| connect(&mut app, name));
    tick(&mut app, 2);
    let ids = [uuid(&app, first), uuid(&app, second)];
    command(&mut a, "f Second");
    tick(&mut app, 1);
    command(&mut b, "f accept First");
    tick(&mut app, 1);
    app.world().resource::<crate::server::Saver>().flush();
    drop(app);

    let mut app = hosted(&folder);
    tick(&mut app, 2);
    assert!(are(&app, ids[0], ids[1]));
    // A new name is noted.
    let (_, _client) = come_back(&mut app, "Renamed", ids[1]);
    let forget = |app: &mut App, name: &str| {
        app.world_mut().send_event(ConsoleCommand {
            sender: Sender::Console,
            text: format!("forget {name}"),
        });
        tick(app, 2);
    };
    forget(&mut app, "Second");
    forget(&mut app, "Renamed"); // Online, so nothing happens.
    assert!(are(&app, ids[0], ids[1]));
    forget(&mut app, "First");
    assert!(!are(&app, ids[0], ids[1]));
    app.world().resource::<crate::server::Saver>().flush();
    let file = std::fs::read_to_string(folder.0.join("data/friends.json")).unwrap();
    assert!(
        !file.contains("First") && !file.contains(&ids[0].to_string()),
        "{file}"
    );
}

#[test]
fn a_file_from_a_newer_version_is_not_written_over() {
    let folder = Folder::new("newer_friends");
    let path = folder.0.join("data/friends.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text = r#"{"version": 99, "people": {}}"#;
    std::fs::write(&path, text).unwrap();
    let mut app = hosted(&folder);
    let [(_, mut a), (_, mut b)] = ["First", "Second"].map(|name| connect(&mut app, name));
    tick(&mut app, 2);
    command(&mut a, "f Second");
    tick(&mut app, 1);
    command(&mut b, "f accept First");
    tick(&mut app, 1);
    app.world().resource::<crate::server::Saver>().flush();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    assert_eq!(app.world().resource::<Friends>().book.version, 1);
    assert!(serde_json::from_str::<Book>("{}").is_ok());
}
