use super::*;
use crate::maps::files;
use crate::maps::library::{self, INCLUDED};

const FILE: &str = r#"
spawn = { at = [0.5, 65, 4.5], yaw = 180 }

[[npc]]
id = "solo"
at = [-8.5, 65, -3.5]
skin = "default:10"
lines = ["&eHi {player}", "{players:solo}"]
click = { play = "solo" }

[[npc]]
id = "rules"
at = [1, 65, 1]
yaw = 90
skin = "Notch"
texture = { value = "abc", signature = "def" }
click = { command = "/stats {player}" }

[[text]]
id = "welcome"
at = [0.5, 67, 0.5]
lines = ["&6Welcome"]

[[board]]
id = "best"
at = [-8.5, 65, -8.5]
shows = "final_kills"

[[gate]]
id = "ruins"
from = [9, 67, -4]
to = [9, 65, 2]
leads = { at = [20.5, 70, 0.5], yaw = 90 }
"#;

fn included_lobby() -> Places {
    let (name, bundle) = INCLUDED[0];
    library::included(name, bundle).lobby.unwrap().places
}

#[test]
fn the_trapdoors_of_the_included_lobby_lie_against_a_block() {
    let (name, bundle) = INCLUDED[0];
    let blocks = library::included(name, bundle).lobby.unwrap().blocks;
    let mut count = 0;
    for (pos, state) in blocks.iter() {
        if state.get(PropName::Open) != Some(PropValue::True)
            || !state.to_kind().to_str().ends_with("_trapdoor")
        {
            continue;
        }
        let (x, z) = match state.get(PropName::Facing).unwrap() {
            PropValue::North => (0, 1),
            PropValue::South => (0, -1),
            PropValue::East => (-1, 0),
            _ => (1, 0),
        };
        let behind = BlockPos::new(pos.x + x, pos.y, pos.z + z);
        let there = !blocks.get(behind).is_air();
        assert!(there, "the trapdoor at {pos:?} floats");
        count += 1;
    }
    assert!(count > 200, "{count}");
}

#[test]
fn a_click_for_bots_is_for_a_mode_without_teams() {
    let file = |mode| FILE.replace("{ play = \"solo\" }", &format!("{{ bots = \"{mode}\" }}"));
    let places = parse(&file("solo")).unwrap();
    assert_eq!(places.npcs[0].click, Click::Bots(Mode::Solo));
    // As it is written, it can be read again.
    assert_eq!(parse(&places.write()).unwrap().npcs[0], places.npcs[0]);
    let wrong = parse(&file("doubles")).unwrap_err().join("\n");
    assert!(
        wrong.contains("npc solo") && wrong.contains("alone"),
        "{wrong}"
    );
}

#[test]
fn a_file_is_read_as_it_is_meant() {
    let places = parse(FILE).unwrap();
    assert_eq!(places.spawn.unwrap().yaw, 180.0);
    let [solo, rules] = places.npcs.as_slice() else {
        panic!("two characters");
    };
    assert_eq!(solo.spot.at, DVec3::new(-8.5, 65.0, -3.5));
    assert_eq!(
        (&solo.skin, &solo.click),
        (&Skin::Default(10), &Click::Play(Mode::Solo))
    );
    assert!(
        matches!(&rules.skin, Skin::Player { name, texture: Some(texture) }
        if name == "Notch" && texture.signature.as_deref() == Some("def"))
    );
    assert!(matches!(&rules.click, Click::Command(line) if line.source() == "stats {player}"));
    assert_eq!(places.texts[0].lines[0].source(), "&6Welcome");
    assert_eq!(
        (places.boards[0].shows, places.boards[0].places),
        (Shows::FinalKills, 10)
    );
    let gate = &places.gates[0];
    assert_eq!(gate.blocks.min, BlockPos::new(9, 65, -4));
    assert_eq!(gate.blocks.max, BlockPos::new(9, 67, 2));
    assert_eq!(gate.leads.yaw, 90.0);
    for (x, y, z, touches) in [
        (8.6, 65.0, 0.0, false),
        (8.8, 65.0, 0.0, true),
        (10.2, 67.9, 3.2, true),
        (9.5, 68.0, 0.0, false),
        (9.5, 65.0, 3.4, false),
    ] {
        assert_eq!(gate.touches(DVec3::new(x, y, z)), touches, "{x} {y} {z}");
    }
    // Nothing at all is fine too.
    assert_eq!(parse("").unwrap(), Places::default());
}

#[test]
fn every_mistake_is_named_with_its_line() {
    let wrong = |text: &str| parse(text).unwrap_err().join("\n");
    let npc = |rest: &str| wrong(&format!("[[npc]]\nid = \"a\"\n{rest}"));
    assert!(wrong("[[npc]]\nid = 5").contains("places.toml line 2"));
    assert!(npc("yaw = 5").contains("line 1: npc a: at is missing"));
    assert!(npc("at = [0, 9000, 0]").contains("too far"));
    assert!(npc("at = [0, 65, 0]\nskin = \"default:18\"").contains("default:17"));
    assert!(npc("at = [0, 65, 0]\nskin = \"no such\"").contains("no skin"));
    assert!(npc("at = [0, 65, 0]\nclick = { play = \"chess\" }").contains("no mode"));
    assert!(npc("at = [0, 65, 0]\nclick = { fly = \"up\" }").contains("line 4"));
    assert!(npc("at = [0, 65, 0]\nlines = [\"{plaier}\"]").contains("{plaier}"));
    assert!(npc("at = [0, 65, 0]\ncolour = 1").contains("colour"));
    assert!(wrong("[[text]]\nid = \"A b\"\nat = [0, 65, 0]\nlines = []").contains("small letters"));
    let twice = "[[text]]\nid = \"a\"\nat = [0, 65, 0]\nlines = []\n".repeat(2);
    assert!(wrong(&twice).contains("line 5: there are two"));
    let gate = |start: &str, x: i32| {
        wrong(&format!(
            "{start}\n[[gate]]\nid = \"a\"\nfrom = [0, 65, 0]\nto = [0, 67, 0]\n\
             leads = {{ at = [{x}, 65, 0] }}\n"
        ))
    };
    let lobby = "spawn = { at = [9, 65, 9] }";
    assert!(gate("", 5).contains("line 2: gate a: only a lobby"));
    assert!(gate(lobby, 0).contains("line 2: gate a: it leads into a gate"));
    assert!(gate(lobby, 40_000).contains("line 2: gate a: leads: at is too far"));
    // All of them at once.
    let both = "[[npc]]\nid = \"a\"\n[[npc]]\nid = \"b\"\n";
    assert_eq!(parse(both).unwrap_err().len(), 2);
}

#[test]
fn the_shopkeepers_of_a_match_can_look_different() {
    let file = "[[npc]]\nid = \"shop\"\nskin = \"default:3\"\nlines = [\"&aBUY\"]\n";
    let places = parse(file).unwrap();
    assert!(places.npcs.is_empty());
    let [shop, upgrades] = &places.keepers;
    assert_eq!(shop.skin(false), Skin::Default(3));
    assert_eq!(shop.lines(false)[0].source(), "&aBUY");
    assert_eq!(upgrades.skin(true), Skin::Default(5));
    let moved = format!("{file}at = [0, 65, 0]\n");
    assert!(parse(&moved).unwrap_err()[0].contains("a sign says where"));
}

#[test]
fn the_first_file_says_what_the_signs_say() {
    for places in [included_lobby(), parse(FILE).unwrap(), Places::default()] {
        let mut written = places.clone();
        // A looked-up skin is added by whoever looked it up.
        for npc in &mut written.npcs {
            if let Skin::Player { texture, .. } = &mut npc.skin {
                *texture = None;
            }
        }
        assert_eq!(parse(&written.write()).unwrap(), written);
    }
    // The examples in it work once their # is gone.
    for part in [EXAMPLE, KEEPER_EXAMPLE] {
        let lines = part.lines().skip_while(|line| !line.starts_with("# [["));
        let lines = lines.filter(|line| !line.contains("can also be") && !line.contains("or in a"));
        let text: String = lines
            .map(|line| format!("{}\n", line[1..].trim()))
            .collect();
        parse(&text).unwrap_or_else(|error| panic!("{error:?} in {text}"));
    }
}

#[test]
fn an_update_replaces_a_map_only_if_its_places_were_not_changed() {
    let folder = crate::game::support::Folder::new("places-update");
    let (name, bundle) = INCLUDED[0];
    let with = files::unbundle(bundle).unwrap();
    // As lobbies were packed before: Rustbed wrote their file.
    let mut without = with.clone();
    without.remove(NAME);
    let digest = files::digest(&with);
    assert_eq!(digest, files::digest(&without));
    let mut new = with.clone();
    new.insert("map.toml".into(), b"name = \"Newer\"\n".to_vec());
    let rates = Default::default();
    let all = [&without, &with].map(|old| [(old, false), (old, true)]);
    for (old, touched) in all.into_iter().flatten() {
        let map = folder.0.join(name);
        let _ = std::fs::remove_dir_all(&map);
        files::unpack(old, &map, &[]).unwrap();
        library::load_entry(&folder.0, name, &rates, "lobby").unwrap();
        let path = map.join(NAME);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(untouched(&text), "{text}");
        if touched {
            std::fs::write(&path, text.replace("# at ", "# At ")).unwrap();
        }
        files::unpack(&new, &map, &[&digest]).unwrap();
        let settings = std::fs::read_to_string(map.join("map.toml")).unwrap();
        assert_eq!(settings.contains("Newer"), !touched);
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(untouched(&text), !touched);
    }
}

#[test]
fn new_guides_reach_a_lobby_whose_blocks_stay_the_same() {
    let folder = crate::game::support::Folder::new("places-only");
    let (name, bundle) = INCLUDED[0];
    let new = files::unbundle(bundle).unwrap();
    let mut old = new.clone();
    old.insert(NAME.into(), seal(FILE.into()).into_bytes());
    let map = folder.0.join(name);
    let places = || std::fs::read(map.join(NAME)).unwrap();
    files::unpack(&old, &map, &[]).unwrap();
    files::unpack(&new, &map, &[]).unwrap();
    assert_eq!(&places(), &new[NAME]);

    // Not over a host's own file, nor into a world of their own.
    let own = seal(FILE.into()).replace("welcome", "hello").into_bytes();
    std::fs::write(map.join(NAME), &own).unwrap();
    files::unpack(&new, &map, &[]).unwrap();
    assert_eq!(places(), own);
    std::fs::write(map.join(NAME), &old[NAME]).unwrap();
    std::fs::write(map.join("level.dat"), "their own").unwrap();
    files::unpack(&new, &map, &[]).unwrap();
    assert_eq!(&places(), &old[NAME]);
}

#[test]
fn a_lobby_whose_file_has_a_mistake_still_loads() {
    let mut files = files::unbundle(INCLUDED[0].1).unwrap();
    files.insert(NAME.into(), FILE.as_bytes().to_vec());
    let load = |files| library::load("lobby", &Files::Memory(files), None, true);
    let report = load(files.clone());
    let lobby = report.lobby.unwrap();
    assert_eq!((lobby.spawn, lobby.yaw), ([0.5, 65.0, 4.5], 180.0));
    assert_eq!(lobby.places, parse(FILE).unwrap());
    // One with a mistake is not used, and is named.
    files.insert(NAME.into(), b"spawn = 5".to_vec());
    let report = load(files);
    let left = report.lobby.unwrap().places;
    assert!(left.spawn.is_some() && left.npcs.is_empty());
    assert_eq!(report.misplaced.len(), 1);
}

#[test]
fn the_signs_of_a_lobby_without_a_file_place_what_stands_there() {
    use crate::maps::{check::Findings, lobby, markers, source};
    let mut world = source::Source::default();
    let floor = (-9..9).flat_map(|x| (-9..9).map(move |z| BlockPos::new(x, 64, z)));
    for pos in floor {
        world.set(pos, BlockState::STONE).unwrap();
    }
    let signs = [
        ([0, 65, 5], "[lobby]", ""),
        ([-4, 65, 0], "[play]", "solo"),
        ([4, 65, 0], "[play]", "chess"),
        ([-4, 65, 4], "[board]", ""),
        ([4, 65, 4], "[stats]", ""),
    ];
    for (pos, first, second) in signs {
        let lines = [first.into(), second.into(), String::new(), String::new()];
        let (pos, yaw) = (pos.into(), 180.0);
        world.sign(source::Sign { pos, yaw, lines }).unwrap();
    }
    let mut findings = Findings::default();
    let markers = markers::take(&mut world, &mut findings);
    let lobby = lobby::build("lobby", world, &markers, None, &mut findings).unwrap();
    assert_eq!((lobby.spawn, lobby.yaw), ([0.5, 65.0, 5.5], 180.0));
    let [guide] = lobby.places.npcs.as_slice() else {
        panic!("one guide");
    };
    assert_eq!(guide.click, Click::Play(Mode::Solo));
    let shows: Vec<_> = lobby
        .places
        .boards
        .iter()
        .map(|board| board.shows)
        .collect();
    assert_eq!(shows, [Shows::Wins, Shows::Own]);
    let found: Vec<_> = findings.0.iter().map(|one| one.text.as_str()).collect();
    assert!(found.iter().any(|text| text.contains("[play] at 4 65 0")));
    assert_eq!(parse(&lobby.places.write()).unwrap(), lobby.places);
}
