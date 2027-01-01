use std::fs;

use valence::protocol::profile::Property;

use super::*;
use crate::game::hologram::Hologram;
use crate::game::npc::Npc;
use crate::game::support::*;
use crate::maps::HostedMaps;
use crate::server::tests::{host, run, told, Scratch};

/// The loader, which knows the skins of two players. Nobody asks Mojang.
#[derive(Resource)]
struct Loader(Overheard);

fn answer(mut loader: ResMut<Loader>, mut found: EventWriter<SkinFound>) {
    for message in loader.0.take() {
        let ToLoader::Skin { ticket, name } = message else {
            continue;
        };
        let skin = match name.as_str() {
            "Notch" | "Jeb" => Ok(Some(Property {
                name: "textures".into(),
                value: format!("skin of {name}"),
                signature: Some("signed".into()),
            })),
            "Offline" => Err("no answer".into()),
            _ => Ok(None),
        };
        found.send(SkinFound { ticket, skin });
    }
}

/// A server with its real maps, and an admin in its lobby.
fn server(scratch: &Scratch) -> (App, Entity, MockClientHelper) {
    let mut app = host(scratch);
    let loader = Loader(overhear(&mut app));
    app.insert_resource(MapsDir(scratch.dir().maps()))
        .insert_resource(loader)
        .add_systems(Last, answer)
        .add_plugins(HostedMaps);
    let (boss, mut client) = connect(&mut app, "Boss");
    run(&mut app, "op Boss");
    tick(&mut app, 2);
    told(&mut client);
    (app, boss, client)
}

/// Types a command and returns the answer.
fn say(app: &mut App, client: &mut MockClientHelper, line: &str) -> String {
    told(client);
    command(client, line);
    tick(app, 3);
    told(client).join("\n")
}

fn file(app: &App, scratch: &Scratch, map: &str) -> String {
    app.world().resource::<Saver>().flush();
    fs::read_to_string(scratch.dir().maps().join(map).join(places::NAME)).unwrap()
}

/// Where the text of each floating text is.
fn shown(app: &mut App, wanted: &str) -> usize {
    let world = app.world_mut();
    let mut texts = world.query_filtered::<&Hologram, Without<Despawned>>();
    let lines = texts.iter(world).flat_map(|text| &text.lines);
    lines.filter(|line| *line == wanted).count()
}

fn npcs(app: &mut App) -> Vec<(DVec3, Vec<Property>)> {
    let world = app.world_mut();
    let mut npcs = world.query_filtered::<(&Position, &Npc), Without<Despawned>>();
    npcs.iter(world)
        .map(|(at, npc)| (at.0, npc.skin.clone()))
        .collect()
}

#[test]
fn an_npc_is_made_changed_and_removed_in_game() {
    let scratch = Scratch::new("editor-npc");
    let (mut app, boss, mut client) = server(&scratch);
    let path = scratch.dir().maps().join("lobby").join(places::NAME);
    let text = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("# my own note\n{text}")).unwrap();
    let before = npcs(&mut app).len();
    move_player(&mut app, boss, DVec3::new(3.2, 66.0, 1.9));
    assert!(say(&mut app, &mut client, "npc create helper").contains("Made the npc helper"));
    assert_eq!(npcs(&mut app).len(), before + 1);
    assert!(npcs(&mut app)
        .iter()
        .any(|npc| npc.0 == DVec3::new(3.5, 66.0, 1.5)));
    assert_eq!(shown(&mut app, "§ehelper"), 1);
    say(&mut app, &mut client, "npc line helper 1 &aHello {player}");
    say(&mut app, &mut client, "npc line helper 2 second");
    say(
        &mut app,
        &mut client,
        "npc click helper message &aHi, {player}!",
    );
    assert_eq!(shown(&mut app, "§ehelper"), 0);
    let said = say(&mut app, &mut client, "npc line helper 1 {nobody}");
    assert!(
        said.contains("§cNpc helper: {nobody} means nothing"),
        "{said}"
    );
    let said = say(&mut app, &mut client, "npc create helper");
    assert!(said.contains("already"), "{said}");
    assert!(say(&mut app, &mut client, "npc list").contains("helper"));
    let text = file(&app, &scratch, "lobby");
    assert!(text.starts_with("# my own note"), "{text}");
    let places = places::parse(&text).unwrap();
    let helper = places.npcs.iter().find(|npc| npc.id == "helper").unwrap();
    let lines: Vec<_> = helper.lines.iter().map(|line| line.source()).collect();
    assert_eq!(lines, ["&aHello {player}", "second"]);
    assert_eq!(app.world().resource::<Lobby>().places, places);

    move_player(&mut app, boss, DVec3::new(-2.0, 66.0, 1.9));
    say(&mut app, &mut client, "npc move helper");
    assert!(npcs(&mut app)
        .iter()
        .any(|npc| npc.0 == DVec3::new(-1.5, 66.0, 1.5)));
    say(&mut app, &mut client, "npc remove helper");
    assert_eq!(npcs(&mut app).len(), before);
    assert!(!file(&app, &scratch, "lobby").contains("helper"));
    // It is as before, but the file is the host's now.
    assert!(!places::untouched(&file(&app, &scratch, "lobby")));
}

#[test]
fn a_skin_is_looked_up_once_and_kept_in_the_file() {
    let scratch = Scratch::new("editor-skin");
    let (mut app, _, mut client) = server(&scratch);
    let has = |app: &mut App, name: &str| {
        let value = format!("skin of {name}");
        npcs(app)
            .iter()
            .any(|npc| npc.1.iter().any(|one| one.value == value))
    };
    let mut heard = say(&mut app, &mut client, "npc skin solo Notch");
    tick_until(&mut app, |app| {
        app.world()
            .resource::<Lobby>()
            .places
            .npcs
            .iter()
            .any(|npc| {
                matches!(
                    &npc.skin,
                    Skin::Player {
                        texture: Some(_),
                        ..
                    }
                )
            })
    });
    tick(&mut app, 2);
    assert!(has(&mut app, "Notch"));
    heard += &told(&mut client).join("\n");
    assert!(heard.contains("solo now looks like Notch"), "{heard}");
    assert!(file(&app, &scratch, "lobby").contains("skin of Notch"));
    // Who does not exist, or cannot be asked for, changes nothing.
    for (name, why) in [("Nobody", "no player called"), ("Offline", "no answer")] {
        told(&mut client);
        command(&mut client, &format!("npc skin solo {name}"));
        let mut heard = String::new();
        for _ in 0..500 {
            tick(&mut app, 1);
            heard += &told(&mut client).join("\n");
            if heard.contains(why) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(
            heard.contains(why) && heard.contains("keeps the skin"),
            "{heard}"
        );
        assert!(has(&mut app, "Notch"));
    }
    // A name that the host wrote is looked up by itself.
    let path = scratch.dir().maps().join("lobby").join(places::NAME);
    let text = file(&app, &scratch, "lobby").replace("skin = \"default:12\"", "skin = \"Jeb\"");
    fs::write(&path, text).unwrap();
    run(&mut app, "reload");
    for _ in 0..500 {
        tick(&mut app, 1);
        if has(&mut app, "Jeb") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(has(&mut app, "Jeb") && has(&mut app, "Notch"));
    assert!(file(&app, &scratch, "lobby").contains("skin of Jeb"));
}

#[test]
fn texts_and_boards_are_made_in_game() {
    let scratch = Scratch::new("editor-text");
    let (mut app, _, mut client) = server(&scratch);
    say(&mut app, &mut client, "text create hello &6Welcome all");
    say(&mut app, &mut client, "text line hello 2 &7second");
    assert_eq!(
        (
            shown(&mut app, "§6Welcome all"),
            shown(&mut app, "§7second")
        ),
        (1, 1)
    );
    say(&mut app, &mut client, "text line hello 1 -");
    assert_eq!(
        (
            shown(&mut app, "§6Welcome all"),
            shown(&mut app, "§7second")
        ),
        (0, 1)
    );
    say(&mut app, &mut client, "board create killers kills");
    assert_eq!(shown(&mut app, "§b§lTop Kills"), 1);
    say(&mut app, &mut client, "board remove killers");
    assert_eq!(shown(&mut app, "§b§lTop Kills"), 0);
    assert!(say(&mut app, &mut client, "board create a nonsense").contains("Usage"));
    // The console has no place to stand, but can take things away.
    run(&mut app, "text create other text");
    assert!(!file(&app, &scratch, "lobby").contains("other"));
    run(&mut app, "text remove hello");
    assert_eq!(shown(&mut app, "§7second"), 0);
}

#[test]
fn only_admins_can_use_or_see_the_commands() {
    let scratch = Scratch::new("editor-rights");
    let (mut app, _, _boss) = server(&scratch);
    let (_, mut other) = connect(&mut app, "Other");
    tick(&mut app, 2);
    let before = file(&app, &scratch, "lobby");
    for line in [
        "npc create a",
        "text create a b",
        "board create a wins",
        "setspawn",
        "setlobby sky_temple",
    ] {
        let said = say(&mut app, &mut other, line);
        assert!(
            said.contains("§cYou cannot use this command."),
            "{line}: {said}"
        );
    }
    let help = say(&mut app, &mut other, "help");
    assert!(
        !help.contains("/npc") && !help.contains("/setlobby"),
        "{help}"
    );
    assert_eq!(file(&app, &scratch, "lobby"), before);
}

#[test]
fn a_change_in_a_match_is_for_its_map() {
    let scratch = Scratch::new("editor-match");
    let (mut app, _, mut client) = server(&scratch);
    let lobby = file(&app, &scratch, "lobby");
    queue(&mut client, Mode::Solo);
    tick(&mut app, 5);
    let map = round(&app, Mode::Solo).map.name.clone();
    say(&mut app, &mut client, "text create note &bGood luck");
    say(&mut app, &mut client, "npc line shop 1 &aBUY HERE");
    assert_eq!(shown(&mut app, "§bGood luck"), 1);
    assert_eq!(shown(&mut app, "§aBUY HERE"), 8);
    assert!(say(&mut app, &mut client, "npc move shop").contains("signs of the map"));
    assert!(say(&mut app, &mut client, "setspawn").contains("lobby"));
    let text = file(&app, &scratch, &map);
    assert!(
        text.contains("Good luck") && text.contains("BUY HERE"),
        "{text}"
    );
    assert_eq!(file(&app, &scratch, "lobby"), lobby);
    let maps = &app.world().resource::<Maps>().0;
    let new = maps.iter().find(|one| one.name == map).unwrap();
    assert_eq!(new.places.texts.len(), 1);
}

#[test]
fn another_map_becomes_the_lobby_while_people_play() {
    let scratch = Scratch::new("editor-lobby");
    let (mut app, boss, mut client) = server(&scratch);
    stand_in(&mut app);
    let players = ["Ann", "Ben"].map(|name| connect(&mut app, name));
    let mut players = players.map(|(entity, mut client)| {
        queue(&mut client, Mode::Solo);
        (entity, client)
    });
    tick(&mut app, START_DELAY + 10);
    assert!(round(&app, Mode::Solo).playing());
    let played = round(&app, Mode::Solo).map.name.clone();
    let count = app.world().entities().len();
    let config = scratch.path().join("config.toml");
    let comments = fs::read_to_string(&config).unwrap().matches('#').count();

    let choices = ["sky_temple", "dune_ruins"];
    let new = choices.into_iter().find(|name| *name != played).unwrap();
    assert!(say(&mut app, &mut client, "setlobby nowhere").contains("no map called"));
    let said = say(&mut app, &mut client, &format!("setlobby {new}"));
    assert!(said.contains(&format!("{new} is the lobby now")), "{said}");
    let layer = app.world().resource::<Layers>().lobby;
    let spawn = DVec3::from(app.world().resource::<Lobby>().spawn);
    let of = |app: &App, who: Entity| {
        (
            app.world().get::<VisibleChunkLayer>(who).unwrap().0,
            app.world().get::<Position>(who).unwrap().0,
        )
    };
    assert_eq!(of(&app, boss), (layer, spawn));
    // The match goes on, and whoever leaves it comes to the new lobby.
    assert!(round(&app, Mode::Solo).playing());
    assert_eq!(player(&app, players[0].0).life, Life::Alive);
    command(&mut players[0].1, "lobby");
    tick(&mut app, 4);
    assert_eq!(of(&app, players[0].0), (layer, spawn));
    tick(&mut app, 25);
    // Nothing of the old one stays: its characters, texts and world.
    assert!(app.world().entities().len() < count);
    let maps = |app: &App| {
        let maps = &app.world().resource::<Maps>().0;
        maps.iter().any(|map| map.name == new)
    };
    assert!(!maps(&app));

    // It is kept for the next start, with the spawn that is set now.
    move_player(&mut app, boss, spawn + DVec3::new(2.0, 0.0, 0.0));
    assert!(say(&mut app, &mut client, "setspawn").contains("Players now arrive"));
    app.world().resource::<Saver>().flush();
    let text = fs::read_to_string(&config).unwrap();
    assert!(text.contains(&format!("lobby = \"{new}\"")), "{text}");
    assert_eq!(text.matches('#').count(), comments);
    let settings = crate::server::config_file::read(&scratch.dir())
        .unwrap()
        .settings;
    assert_eq!(settings.lobby, new);
    run(&mut app, "reload");
    assert_eq!(app.world().resource::<Lobby>().name, new);
    assert_eq!(app.world().resource::<Lobby>().spawn[0], spawn.x + 2.0);
    assert_eq!(app.world().resource::<Layers>().lobby, layer);

    // Back again: the map can be played once more.
    say(&mut app, &mut client, "setlobby lobby");
    assert!(maps(&app));
    assert_eq!(shown(&mut app, "§e§lCLICK TO PLAY"), 6);
}
