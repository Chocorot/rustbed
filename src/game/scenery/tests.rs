use valence::protocol::packets::play::{EntityTrackerUpdateS2c, PlayerListS2c};
use valence::protocol::profile::Property;

use super::*;
use crate::game::npc::Npc;
use crate::game::support::*;
use crate::maps::places::{parse, Places};

fn furnish(app: &mut App, file: &str) {
    let mut places = parse(file).unwrap();
    let mut lobby = app.world_mut().resource_mut::<Lobby>();
    places.spawn = lobby.places.spawn;
    lobby.set_places(places);
    tick(app, 2);
}

fn bodies(app: &mut App) -> Vec<(Entity, i32, DVec3)> {
    let world = app.world_mut();
    let mut npcs =
        world.query_filtered::<(Entity, &EntityId, &Position, &Npc), Without<Despawned>>();
    let all = npcs.iter(world);
    all.map(|(entity, id, at, _)| (entity, id.get(), at.0))
        .collect()
}

fn texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut texts = world.query_filtered::<&Hologram, Without<Despawned>>();
    texts.iter(world).map(|text| text.lines.join("|")).collect()
}

fn click_on(app: &mut App, player: Entity, client: &mut MockClientHelper) -> Vec<String> {
    let (_, id, at) = bodies(app)[0];
    move_player(app, player, at + DVec3::Z);
    tick(app, 1);
    hush([&mut *client]);
    client.send(&PlayerInteractEntityC2s {
        entity_id: VarInt(id),
        interact: EntityInteraction::Interact(Hand::Main),
        sneaking: false,
    });
    tick(app, 3);
    said(client)
}

#[test]
fn only_what_differs_is_replaced() {
    let mut app = setup(true);
    tick(&mut app, 2);
    let count = app.world().entities().len();
    let before = app.world().resource::<Lobby>().places.clone();
    let npc = |id: &str, x: i32| {
        format!("[[npc]]\nid = \"{id}\"\nat = [{x}, 65, 0]\nlines = [\"{id}\"]\n")
    };
    furnish(&mut app, &(npc("a", 1) + &npc("b", 2)));
    let first = bodies(&mut app);
    assert_eq!(first.len(), 2);
    furnish(
        &mut app,
        &(npc("a", 1)
            + &npc("b", 5)
            + "[[text]]\nid = \"t\"\nat = [0, 66, 0]\nlines = [\"&aon {map}\"]\n"),
    );
    let second = bodies(&mut app);
    assert_eq!(second.iter().filter(|npc| first.contains(npc)).count(), 1);
    assert!(second.iter().any(|npc| npc.2.x == 5.0));
    let mut shown = texts(&mut app);
    shown.sort();
    assert_eq!(shown, ["a", "b", "§aon Lobby"]);
    // Nothing is left over when all is as before.
    app.world_mut().resource_mut::<Lobby>().set_places(before);
    tick(&mut app, 3);
    assert_eq!(app.world().entities().len(), count);
}

#[test]
fn a_text_can_greet_each_player_by_name() {
    let mut app = setup(true);
    furnish(
        &mut app,
        "[[text]]\nid = \"t\"\nat = [0, 66, 0]\nlines = [\"Hi {player}\", \"{online} here\"]\n",
    );
    let mut clients = ["First", "Second"].map(|name| connect(&mut app, name).1);
    tick(&mut app, 12);
    assert!(texts(&mut app).is_empty(), "nobody shares it");
    for (client, own, other) in [(0, "First", "Second"), (1, "Second", "First")] {
        let frames = clients[client].collect_received().0;
        let shown: Vec<_> = frames
            .iter()
            .filter_map(|frame| frame.decode::<EntityTrackerUpdateS2c>().ok())
            .map(|packet| String::from_utf8_lossy(packet.tracked_values.0).into_owned())
            .collect();
        assert!(shown.iter().any(|text| text.contains(&format!("Hi {own}"))));
        assert!(!shown
            .iter()
            .any(|text| text.contains(&format!("Hi {other}"))));
        assert!(shown.iter().any(|text| text.contains("2 here")));
    }
}

#[test]
fn a_click_runs_a_command_with_the_rights_of_the_player() {
    let mut app = setup(true);
    let (player, mut client) = connect(&mut app, "First");
    let npc = |click: &str| format!("[[npc]]\nid = \"a\"\nat = [0.5, 65, 0.5]\nclick = {click}\n");
    furnish(&mut app, &npc("{ message = \"&eHi {player}\" }"));
    assert_eq!(click_on(&mut app, player, &mut client), ["§eHi First"]);
    furnish(&mut app, &npc("{ command = \"help\" }"));
    assert!(!click_on(&mut app, player, &mut client).is_empty());
    // An admin command stays one.
    furnish(&mut app, &npc("{ command = \"map list\" }"));
    let plain = click_on(&mut app, player, &mut client);
    let typed = {
        command(&mut client, "map list");
        tick(&mut app, 2);
        said(&mut client)
    };
    assert_eq!(plain, typed);
    app.world_mut().resource_mut::<Settings>().admins = vec!["First".into()];
    assert_ne!(click_on(&mut app, player, &mut client), plain);
    furnish(&mut app, &npc("{ maps = \"solo\" }"));
    click_on(&mut app, player, &mut client);
    assert!(app.world().get::<OpenInventory>(player).is_some());
}

#[test]
fn a_character_can_have_the_skin_of_a_player() {
    let mut app = setup(true);
    let (_, mut client) = connect(&mut app, "First");
    furnish(&mut app, "[[npc]]\nid = \"a\"\nat = [0, 65, 0]\nskin = \"Notch\"\ntexture = { value = \"v\", signature = \"s\" }\n");
    let frames = client.collect_received().0;
    let texture = Property {
        name: "textures".into(),
        value: "v".into(),
        signature: Some("s".into()),
    };
    assert!(frames
        .iter()
        .filter_map(|frame| frame.decode::<PlayerListS2c>().ok())
        .any(|packet| packet
            .entries
            .iter()
            .any(|entry| !entry.listed && entry.properties.contains(&texture))));
}

#[test]
fn a_match_has_what_its_map_says() {
    let mut app = setup(true);
    let file = "[[npc]]\nid = \"shop\"\nlines = [\"&aBUY\"]\n[[text]]\nid = \"t\"\nat = [0, 90, 0]\nlines = [\"on {map}\"]\n";
    let places: Places = parse(file).unwrap();
    let mut maps = app.world_mut().resource_mut::<matches::Maps>();
    for map in &mut maps.0 {
        std::sync::Arc::make_mut(map).places = places.clone();
    }
    solo(&mut app);
    let title = round(&app, Mode::Solo).map.title.clone();
    let shown = texts(&mut app);
    assert_eq!(shown.iter().filter(|text| *text == "§aBUY").count(), 8);
    assert_eq!(
        shown
            .iter()
            .filter(|text| text.starts_with("§b§lTEAM UPGRADES"))
            .count(),
        8
    );
    assert!(shown.contains(&format!("on {title}")));
}

#[test]
fn who_plays_against_bots_is_counted_apart_and_bots_are_not() {
    let mut app = setup(true);
    furnish(
        &mut app,
        "[[text]]\nid = \"a\"\nat = [0, 70, 0]\n\
         lines = [\"{players} {players:solo} {players:bots}\"]",
    );
    let (_, mut first) = connect(&mut app, "First");
    let (_, mut second) = connect(&mut app, "Second");
    tick(&mut app, 3);
    command(&mut first, "playbots noob 2");
    queue(&mut second, Mode::Solo);
    tick(&mut app, 30);
    let found = texts(&mut app);
    assert!(found.contains(&"2 1 1".to_owned()), "{found:?}");
}
