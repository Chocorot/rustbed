use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

use valence::nbt::{compound, Compound, List, Value};

use super::files::{self, Files};
use super::library::{self, Report};
use super::source::Source;
use super::*;
use crate::arena::{self, Mode};
use crate::game::commands::{ConsoleCommand, Sender};
use crate::game::support::*;
use crate::map::Map;

/// The included arenas, read once for all tests.
fn arenas() -> Vec<Arc<Map>> {
    static ARENAS: OnceLock<Vec<Arc<Map>>> = OnceLock::new();
    let read = || included().into_iter().filter_map(|report| report.map);
    ARENAS.get_or_init(|| read().collect()).clone()
}

fn text(report: &Report) -> String {
    report.lines().join("\n")
}

/// The files of the small world with every marker, saved by 1.20.1 (`old`) or
/// saved again by the official 26.4.1 server (`new`).
fn fixture(age: &str) -> BTreeMap<String, Vec<u8>> {
    let bundle: &[u8] = match age {
        "old" => include_bytes!("fixtures/old.bundle"),
        _ => include_bytes!("fixtures/new.bundle"),
    };
    files::unbundle(bundle).unwrap()
}

fn load(files: BTreeMap<String, Vec<u8>>) -> Report {
    library::load("test", &Files::Memory(files), None, false)
}

/// A folder that is removed again when the test ends.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("rustbed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn put(&self, map: &str, files: &BTreeMap<String, Vec<u8>>) {
        files::unpack(files, &self.0.join(map), &[]).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn every_included_map_passes_the_check_without_findings() {
    let reports = included();
    assert_eq!(reports.len(), library::INCLUDED.len());
    for report in &reports {
        assert!(report.loaded(), "{}", text(report));
        // Some maps of the Overcast Community are that wide.
        let mut findings = report.findings.0.iter();
        assert!(
            findings.all(|f| !f.error && f.text.contains("blocks apart")),
            "{}",
            text(report)
        );
    }
    for &mode in Mode::all() {
        let fitting = arenas().iter().filter(|m| m.modes.contains(&mode)).count();
        assert!(fitting >= 2, "{mode:?}");
    }
    for map in arenas() {
        for base in &map.bases {
            let spawn = BlockPos::from(DVec3::from(base.spawn));
            assert!(map.is_protected(spawn), "{} {spawn:?}", map.name);
        }
    }
    let lobby = reports[0].lobby.as_ref().unwrap();
    assert_eq!((lobby.places.npcs.len(), lobby.places.boards.len()), (6, 4));
    assert_eq!(lobby.places.gates.len(), 5);
}

#[test]
fn every_team_of_an_included_map_has_the_same_distances() {
    // The maps of the Overcast Community are a little less even.
    const EVEN: [&str; 8] = [
        "amber_orchard",
        "dune_ruins",
        "frost_harbor",
        "glowcap_hollow",
        "sky_temple",
        "neon_district",
        "cinder_crater",
        "windmill_fields",
    ];
    for map in arenas() {
        let slack = if EVEN.contains(&map.name.as_str()) {
            1.6
        } else {
            9.0
        };
        let feet = |pos| arena::feet(pos);
        let distances: Vec<_> = map
            .bases
            .iter()
            .map(|base| {
                let spawn = DVec3::from(base.spawn);
                let nearest = |places: Vec<DVec3>| {
                    let distances = places.into_iter().map(|place| spawn.distance(place));
                    distances.fold(f64::MAX, f64::min)
                };
                let others = map.bases.iter().filter(|other| other.index != base.index);
                let of = |item| {
                    let sites = map.generators.iter().filter(|site| site.item == item);
                    nearest(sites.map(|site| feet(site.pos)).collect())
                };
                [
                    spawn.distance(feet(base.bed.foot)),
                    spawn.distance(feet(base.forge)),
                    spawn.distance(feet(base.shop)),
                    spawn.distance(feet(base.upgrades)),
                    nearest(others.map(|other| other.spawn.into()).collect()),
                    of(ItemKind::Diamond),
                    of(ItemKind::Emerald),
                    spawn.x.hypot(spawn.z),
                ]
            })
            .collect();
        for (team, found) in distances.iter().enumerate() {
            for (kind, (a, b)) in distances[0].iter().zip(found).enumerate() {
                // Blocks are whole, so turning can move a middle by one.
                assert!(
                    (a - b).abs() <= slack,
                    "{}: team {team} kind {kind}",
                    map.name
                );
            }
        }
    }
}

#[test]
fn clients_can_see_every_included_map_and_each_chunk_has_neighbours() {
    let mut app = setup(true);
    tick(&mut app, 1);
    for map in arenas() {
        let (min, max) = map.chunk_bounds();
        let width = (max[0] - min[0]).max(max[1] - min[1]) - 1;
        assert!(width <= i32::from(arena::MAX_VIEW), "{}: {width}", map.name);
        let world = app.world();
        let layer = map.layer(
            world.resource::<DimensionTypeRegistry>(),
            world.resource::<BiomeRegistry>(),
            world.resource::<Server>(),
        );
        let used = map.blocks.iter().map(|(pos, _)| pos);
        for pos in used.chain([map.build.min, map.build.max]) {
            for (dx, dz) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx, dz))) {
                let near = ChunkPos::new((pos.x >> 4) + dx, (pos.z >> 4) + dz);
                assert!(layer.chunk.chunk(near).is_some(), "{}: {near:?}", map.name);
            }
        }
    }
}

/// A place beside a bed from which it can be dug.
fn beside(base: &Base) -> DVec3 {
    let side = match base.bed.facing {
        PropValue::North | PropValue::South => DVec3::X,
        _ => DVec3::Z,
    };
    arena::feet(base.bed.foot) + side
}

#[test]
fn a_whole_match_can_be_played_on_every_included_map() {
    for map in arenas() {
        let name = map.name.clone();
        let mode = map.modes[0];
        let mut app = setup(true);
        app.world_mut().resource_mut::<Maps>().0 = vec![map.clone()];
        let [(first, mut client), (second, mut other)] =
            ["First", "Second"].map(|name| connect(&mut app, name));
        queue(&mut client, mode);
        queue(&mut other, mode);
        tick(&mut app, 3);
        let waiting = app.world().get::<Position>(first).unwrap().0;
        assert_eq!(waiting, DVec3::from(map.waiting_spawn), "{name}");
        tick(&mut app, START_DELAY + 40);
        let id = match_of(&app, mode);
        let platform = BlockPos::from(waiting - DVec3::Y);
        assert!(!map.blocks.get(platform).is_air(), "{name}");
        assert!(arena_layer(&app, mode)
            .block(platform)
            .unwrap()
            .state
            .is_air());
        let [own, enemy] = [first, second]
            .map(|p| map.bases[player(&app, p).seat().expect("seated").team].clone());
        assert_eq!(
            app.world().get::<Position>(second).unwrap().0,
            enemy.spawn.into()
        );

        // Nobody falls through the floor of a base.
        tick(&mut app, 20);
        assert_eq!(player(&app, second).life, Life::Alive, "{name}");
        move_player(
            &mut app,
            second,
            DVec3::new(300.0, map.void_height - 1.0, 0.0),
        );
        app.update();
        assert!(
            matches!(player(&app, second).life, Life::Respawning(_)),
            "{name}"
        );
        tick(&mut app, RESPAWN_DELAY + 1);
        assert_eq!(player(&app, second).life, Life::Alive, "{name}");

        move_player(&mut app, first, beside(&enemy));
        dig_block(&mut app, &mut client, enemy.bed.foot);
        assert!(
            !round(&app, mode).teams[enemy.index].bed,
            "{name}: bed not broken"
        );
        move_player(
            &mut app,
            second,
            DVec3::new(300.0, map.void_height - 1.0, 0.0),
        );
        tick(&mut app, 2);
        assert_eq!(player(&app, second).life, Life::Eliminated, "{name}");
        assert!(
            matches!(round(&app, mode).phase, Phase::Results(_)),
            "{name}"
        );
        assert!(round(&app, mode).teams[own.index].bed);
        tick(&mut app, RESET_DELAY + 5);
        assert!(app.world().get_entity(id).is_none(), "{name}");
        assert_eq!(player(&app, first).life, Life::Lobby);
    }
}

#[test]
fn old_and_newest_saves_of_a_world_give_the_same_map() {
    let [old, new] = ["old", "new"].map(|age| {
        let report = load(fixture(age));
        assert!(report.findings.0.is_empty(), "{age}: {}", text(&report));
        report.map.unwrap()
    });
    assert_eq!(format!("{:?}", old.bases), format!("{:?}", new.bases));
    assert_eq!(old.build, new.build);
    assert_eq!(old.waiting_spawn, new.waiting_spawn);
    assert_eq!(old.waiting_area, new.waiting_area);
    assert_eq!(old.spectator_spawn, new.spectator_spawn);
    assert_eq!(old.generators.len(), 2);
    assert_eq!(old.modes, [Mode::FourVsFour]);
    let blocks = |map: &Map| map.blocks.iter().collect::<Vec<_>>();
    assert_eq!(blocks(&old), blocks(&new));
    assert_eq!(old.block_entities, new.block_entities);
    // The sign, banner and head that are not markers stay; markers vanish.
    assert_eq!(old.block_entities.len(), 3);
    assert!(old.blocks.get(BlockPos::new(0, 65, -20)).is_air());
    let base = &old.bases[0];
    assert_eq!((base.color.name(), base.yaw), ("Red", 0.0));
    assert_eq!(base.bed.head, BlockPos::new(0, 65, -16));
    assert_eq!(old.bases[1].yaw, 180.0);
}

#[test]
fn signs_of_every_age_are_read() {
    let json = |line: &str| format!(r#"{{"text":"{line}"}}"#);
    let before_1_20 = compound! {
        "Text1" => json("[spawn]"), "Text2" => json("red"),
        "Text3" => r#"{"extra":[{"text":"two "},{"text":"parts"}],"text":""}"#,
        "Text4" => "\"\"",
    };
    let messages = |list| compound! { "front_text" => compound! { "messages" => list } };
    let from_1_20 = messages(List::String(vec![
        json("[spawn]"),
        json("red"),
        r#"["two ",{"text":"parts"}]"#.into(),
        json(""),
    ]));
    let plain = messages(List::String(vec![
        "[spawn]".into(),
        "red".into(),
        "two parts".into(),
        String::new(),
    ]));
    let nbt = messages(List::Compound(vec![
        compound! { "text" => "[spawn]" },
        compound! { "text" => "", "extra" => List::String(vec!["red".into()]) },
        compound! { "text" => "two ", "extra" => List::Compound(vec![compound! { "text" => "parts" }]) },
        Compound::new(),
    ]));
    for data in [before_1_20, from_1_20, plain, nbt] {
        let lines = convert::sign_lines(&data, 3465);
        assert_eq!(lines, ["[spawn]", "red", "two parts", ""]);
    }
    let brackets = messages(List::String(vec!["[1]".into()]));
    assert_eq!(convert::sign_lines(&brackets, 4325)[0], "[1]");
}

#[test]
fn newer_blocks_become_similar_ones() {
    for (new, known) in [
        ("tuff_bricks", BlockState::STONE_BRICKS),
        ("waxed_copper_grate", BlockState::IRON_BARS),
        ("pale_oak_planks", BlockState::BIRCH_PLANKS),
        ("poplar_log", BlockState::BIRCH_LOG),
        ("resin_bricks", BlockState::BRICKS),
        ("something_from_the_future", BlockState::STONE),
    ] {
        let (state, stand_in) = convert::block(&format!("minecraft:{new}"), std::iter::empty());
        assert_eq!(state, known, "{new}");
        assert!(stand_in.is_some(), "{new}");
    }
    // Only the name is new, so there is nothing to tell.
    for (new, known) in [
        ("short_grass", BlockState::GRASS),
        ("iron_chain", BlockState::CHAIN),
    ] {
        assert_eq!(convert::block(new, std::iter::empty()), (known, None));
    }
    let properties = [("facing", "west"), ("half", "top"), ("nonsense", "1")];
    let (stairs, _) = convert::block("tuff_stairs", properties.into_iter());
    assert_eq!(stairs.to_kind(), BlockKind::AndesiteStairs);
    assert_eq!(stairs.get(PropName::Facing), Some(PropValue::West));
}

fn packed(compound: &Compound, gzip: bool) -> Vec<u8> {
    let mut plain = Vec::new();
    valence::nbt::binary::to_binary(compound, &mut plain, "").unwrap();
    let level = flate2::Compression::default();
    if gzip {
        let mut out = flate2::write::GzEncoder::new(Vec::new(), level);
        out.write_all(&plain).unwrap();
        out.finish().unwrap()
    } else {
        let mut out = flate2::write::ZlibEncoder::new(Vec::new(), level);
        out.write_all(&plain).unwrap();
        out.finish().unwrap()
    }
}

/// A region file with one chunk, of these packed bytes, at its corner.
fn region(chunk: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut data = vec![0; 8192];
    let length = chunk.len() + 5;
    data[..4].copy_from_slice(&[0, 0, 2, length.div_ceil(4096) as u8]);
    data.extend(((chunk.len() + 1) as u32).to_be_bytes());
    data.push(2);
    data.extend(chunk);
    data.resize(8192 + length.div_ceil(4096) * 4096, 0);
    BTreeMap::from([("region/r.0.0.mca".into(), data)])
}

#[test]
fn broken_and_hostile_worlds_are_reported_and_never_fatal() {
    let too_old = compound! { "Data" => compound! { "DataVersion" => 2586 } };
    let mut files = fixture("old");
    files.insert("level.dat".into(), packed(&too_old, true));
    let report = load(files);
    assert!(
        text(&report).contains("older than 1.18"),
        "{}",
        text(&report)
    );

    let old_chunk = compound! { "DataVersion" => 2586 };
    let report = load(region(&packed(&old_chunk, false)));
    assert!(
        text(&report).contains("older than 1.18"),
        "{}",
        text(&report)
    );

    // Far more than fits in memory once unpacked.
    let bomb = compound! { "x" => Value::ByteArray(vec![0; 40 << 20]) };
    let report = load(region(&packed(&bomb, false)));
    assert!(text(&report).contains("too much"), "{}", text(&report));

    for broken in [&b"nonsense"[..], &[], &[0x78, 0x9c, 0]] {
        assert!(!load(region(broken)).loaded());
    }
    let cut = BTreeMap::from([("region/r.0.0.mca".into(), vec![1; 100])]);
    assert!(text(&load(cut)).contains("cut off"));
    assert!(!load(BTreeMap::new()).loaded());

    // Damage anywhere is survived, without the last resort of catching panics.
    let good = fixture("new");
    let mut seed = 7_u64;
    for _ in 0..300 {
        let mut files = good.clone();
        let count = files.len() as u64;
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let file = files.values_mut().nth((seed % count) as usize).unwrap();
        for _ in 0..1 + seed % 40 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            // Mostly in the header and the first chunks, where the content is.
            let at = (seed >> 16) as usize % file.len().min(20_000);
            file[at] = (seed >> 8) as u8;
        }
        if seed.is_multiple_of(9) {
            file.truncate((seed >> 24) as usize % file.len());
        }
        let report = load(files);
        assert!(
            !text(&report).contains("could not be read"),
            "{}",
            text(&report)
        );
    }
}

#[test]
fn a_bundle_cannot_write_outside_its_folder() {
    let files = BTreeMap::from([("../escaped".into(), vec![1])]);
    let bundle = files::bundle(&files);
    assert!(files::unbundle(&bundle).is_err());
    assert!(files::unbundle(&bundle[..bundle.len() / 2]).is_err());
}

#[test]
fn a_folder_is_read_but_the_world_is_left_as_it_is() {
    let folder = Folder::new("folder");
    folder.put("fine", &fixture("new"));
    folder.put("bad name!", &fixture("old"));
    std::fs::create_dir(folder.0.join("empty")).unwrap();
    std::fs::write(folder.0.join("notes.txt"), "not a map").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(folder.0.join("fine"), folder.0.join("link")).unwrap();

    let reports = library::load_folder(&folder.0, &Generators::default(), "lobby").unwrap();
    let loaded: Vec<_> = reports
        .iter()
        .filter(|report| report.loaded())
        .map(|report| report.name.as_str())
        .collect();
    assert_eq!(loaded, ["fine"]);
    assert_eq!(reports.len(), if cfg!(unix) { 4 } else { 3 });
    let toml = std::fs::read_to_string(folder.0.join("fine/map.toml")).unwrap();
    assert!(toml.contains("name = \"Fine\"") && toml.contains("modes = []"));
    for (name, bytes) in fixture("new") {
        assert_eq!(
            std::fs::read(folder.0.join("fine").join(name)).unwrap(),
            bytes
        );
    }

    // A changed map.toml is used and kept.
    let changed = "name = \"Mine \\\"§c\\\"\"\nauthor = \"me\"\nmodes = [\"solo\"]\n";
    std::fs::write(folder.0.join("fine/map.toml"), changed).unwrap();
    let report = library::load_entry(&folder.0, "fine", &Generators::default(), "lobby").unwrap();
    assert!(text(&report).contains("needs 8 bases"), "{}", text(&report));
    assert_eq!(report.map.unwrap().title, "Mine \"c\"");
    let kept = std::fs::read_to_string(folder.0.join("fine/map.toml")).unwrap();
    assert_eq!(kept, changed);
}

#[test]
fn included_maps_are_unpacked_once_and_never_overwritten() {
    let folder = Folder::new("unpack");
    library::unpack_included(&folder.0).unwrap();
    let edited = folder.0.join("sky_temple/map.toml");
    std::fs::write(&edited, "name = \"Edited\"\n").unwrap();
    library::unpack_included(&folder.0).unwrap();
    assert_eq!(
        std::fs::read_to_string(edited).unwrap(),
        "name = \"Edited\"\n"
    );
    let reports = library::load_folder(&folder.0, &Generators::default(), "lobby").unwrap();
    let loaded = reports.iter().filter(|report| report.loaded()).count();
    assert_eq!(loaded, library::INCLUDED.len());
    assert!(library::report_of_lobby(&reports, "lobby").is_some());
}

#[test]
fn a_map_that_nobody_changed_is_replaced_by_a_newer_one() {
    let folder = Folder::new("renew");
    let map = folder.0.join("arena");
    let files = |level: &str| {
        BTreeMap::from([
            ("level.dat".to_owned(), level.as_bytes().to_vec()),
            ("region/r.0.0.mca".to_owned(), vec![1, 2, 3]),
        ])
    };
    let old = files::digest(&files("old"));
    let level = || std::fs::read_to_string(map.join("level.dat")).unwrap();
    files::unpack(&files("old"), &map, &[]).unwrap();
    files::unpack(&files("new"), &map, &[]).unwrap();
    assert_eq!(level(), "old", "of a release that is not known");
    // One file more, as when it was opened in Minecraft.
    std::fs::write(map.join("session.lock"), "").unwrap();
    files::unpack(&files("new"), &map, &[&old]).unwrap();
    assert_eq!(level(), "old", "somebody's own");
    std::fs::remove_file(map.join("session.lock")).unwrap();
    files::unpack(&files("new"), &map, &[&old]).unwrap();
    assert_eq!(level(), "new");
}

/// Players look to the middle at their spawn: the item shop is on their left,
/// the upgrades on their right. The waiting platform has a rail all around.
#[test]
fn included_maps_have_their_shops_and_waiting_areas_in_order() {
    for report in included().iter().filter(|report| report.name != "lobby") {
        let map = report.map.as_ref().unwrap();
        for base in &map.bases {
            let yaw = f64::from(base.yaw).to_radians();
            let left = DVec3::new(yaw.cos(), 0.0, yaw.sin());
            let side = |pos| (crate::arena::center(pos) - DVec3::from(base.spawn)).dot(left);
            assert!(side(base.shop) > 3.0, "{} {:?}", report.name, base.color);
            assert!(side(base.upgrades) < -3.0, "{}", report.name);
        }
        let area = map.waiting_area;
        let solid = |x, y, z| map.blocks.get(BlockPos::new(x, y, z)) != BlockState::AIR;
        let floor = map.waiting_spawn[1].floor() as i32 - 1;
        let mut open = vec![(
            map.waiting_spawn[0].floor() as i32,
            map.waiting_spawn[2].floor() as i32,
        )];
        let mut seen = std::collections::HashSet::from([open[0]]);
        while let Some((x, z)) = open.pop() {
            let name = &report.name;
            assert!(solid(x, floor, z), "{name}: a hole at {x} {z}");
            assert!(area.contains(BlockPos::new(x, floor, z)));
            for next in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                // What stands two blocks high cannot be jumped over.
                let (x, z) = next;
                let wall = solid(x, floor + 1, z) && solid(x, floor + 2, z);
                if !wall && seen.insert(next) {
                    open.push(next);
                }
            }
        }
    }
}

#[test]
fn check_and_reload_work_from_the_console_and_keep_running_matches() {
    let folder = Folder::new("reload");
    let mut app = setup(true);
    app.insert_resource(MapsDir(folder.0.clone()))
        .add_plugins(HostedMaps);
    record::<crate::game::commands::Reply>(&mut app);
    let (_, mut client) = connect(&mut app, "First");
    queue(&mut client, Mode::Solo);
    tick(&mut app, 3);
    let running = round(&app, Mode::Solo).map.clone();

    let run = |app: &mut App, line: &str| {
        app.world_mut().send_event(ConsoleCommand {
            sender: Sender::Console,
            text: line.into(),
        });
        tick(app, 2);
        let replies = recorded::<crate::game::commands::Reply>(app);
        replies
            .iter()
            .map(|r| r.text.clone())
            .collect::<Vec<_>>()
            .join("\n")
    };
    folder.put("mine", &fixture("old"));
    let said = run(&mut app, "map check mine");
    assert!(said.contains("mine: 2 bases, 4v4, 0 findings"), "{said}");
    assert!(run(&mut app, "map check ../etc").contains("no map called"));
    assert!(run(&mut app, "map list").contains("sky_temple"));
    run(&mut app, "map reload");
    assert!(run(&mut app, "map list").contains("mine"));
    assert!(app
        .world()
        .resource::<Maps>()
        .0
        .iter()
        .any(|m| m.name == "mine"));
    // The match still has the map that it was made with.
    assert!(Arc::ptr_eq(&running, &round(&app, Mode::Solo).map));
}

#[test]
fn a_reload_shows_new_places_and_a_mistake_keeps_the_old_ones() {
    let folder = Folder::new("reload-places");
    for name in ["lobby", "sky_temple"] {
        let found = library::INCLUDED.iter().find(|(map, _)| *map == name);
        folder.put(name, &files::unbundle(found.unwrap().1).unwrap());
    }
    let mut app = setup(true);
    app.insert_resource(MapsDir(folder.0.clone()))
        .add_plugins(HostedMaps);
    tick(&mut app, 2);
    let write = |app: &mut App, map: &str, text: &str| {
        std::fs::write(folder.0.join(map).join(places::NAME), text).unwrap();
        app.world_mut().send_event(ReloadMaps);
        tick(app, 2);
    };
    let shown = |app: &mut App, wanted: &str| {
        let world = app.world_mut();
        let mut texts =
            world.query_filtered::<&crate::game::hologram::Hologram, Without<Despawned>>();
        let mut texts = texts.iter(world);
        texts.any(|text| text.lines.iter().any(|line| line == wanted))
    };
    let of_map = |app: &App| {
        let maps = &app.world().resource::<Maps>().0;
        let map = maps.iter().find(|map| map.name == "sky_temple");
        map.unwrap().places.texts.len()
    };
    assert!(shown(&mut app, "§e§lCLICK TO PLAY"));
    let text = "[[text]]\nid = \"a\"\nat = [0, 70, 0]\nlines = [\"&anew\"]\n";
    let lobby = format!("spawn = {{ at = [3.5, 65, 3.5] }}\n{text}");
    write(&mut app, "lobby", &lobby);
    write(&mut app, "sky_temple", text);
    for wrong in [false, true] {
        if wrong {
            write(&mut app, "lobby", "[[text]]\nid = 5\n");
            write(&mut app, "sky_temple", "nonsense");
        }
        assert!(shown(&mut app, "§anew") && !shown(&mut app, "§e§lCLICK TO PLAY"));
        assert_eq!(app.world().resource::<Lobby>().spawn, [3.5, 65.0, 3.5]);
        assert_eq!(of_map(&app), 1);
    }
}

/// A map made of blocks and signs given here, with what its check finds.
fn built(change: impl Fn(&mut Source)) -> String {
    let mut source = Source::default();
    let signs = |source: &mut Source, pos: [i32; 3], first: &str, second: &str| {
        source
            .sign(source::Sign {
                pos: pos.into(),
                yaw: 0.0,
                lines: [first.into(), second.into(), String::new(), String::new()],
            })
            .unwrap();
    };
    for (team, x) in [("red", -20), ("blue", 20)] {
        for dx in -4..=4 {
            for dz in -4..=4 {
                source
                    .set(BlockPos::new(x + dx, 64, dz), BlockState::STONE)
                    .unwrap();
            }
        }
        signs(&mut source, [x, 65, 0], "[spawn]", team);
        signs(&mut source, [x, 65, 2], "[generator]", team);
        signs(&mut source, [x, 65, -2], "[shop]", team);
        signs(&mut source, [x + 2, 65, -2], "[upgrades]", team);
    }
    change(&mut source);
    let mut findings = check::Findings::default();
    let markers = markers::take(&mut source, &mut findings);
    build::build(
        "test",
        source,
        &markers,
        &meta::Meta::default(),
        &mut findings,
    );
    let lines: Vec<_> = findings.0.into_iter().map(|f| f.text).collect();
    lines.join("\n")
}

#[test]
fn the_check_names_what_is_missing_and_where() {
    let found = built(|_| {});
    for expected in [
        "Red has no bed within 32 blocks of its spawn at -20 65 0",
        "Blue has no chest",
        "Blue has no ender chest",
        "there is no diamond generator",
        "there is no emerald generator",
        "there is no [waiting] sign",
        "there are no [corner] signs",
        "there is no [center] sign",
    ] {
        assert!(found.contains(expected), "{expected:?} is not in {found}");
    }

    let found = built(|source| {
        let bed = BlockState::RED_BED.set(PropName::Facing, PropValue::South);
        let foot = bed.set(PropName::Part, PropValue::Foot);
        source.set(BlockPos::new(0, 65, 0), foot).unwrap();
        let head = bed.set(PropName::Part, PropValue::Head);
        source.set(BlockPos::new(0, 65, 1), head).unwrap();
        source
            .set(BlockPos::new(-20, 66, 0), BlockState::STONE)
            .unwrap();
        for dx in -4..=4 {
            for dz in -4..=4 {
                source.blocks.set([20 + dx, 64, dz], BlockState::AIR);
            }
        }
        source
            .set(BlockPos::new(60, 300, 0), BlockState::STONE)
            .unwrap();
    });
    for expected in [
        "Red and Blue share the bed at 0 65 0",
        "Red's [spawn] at -20 65 0 is inside a block",
        "Blue's [spawn] at 20 65 0 is over the void",
        "1 above 255, such as at 60 300 0",
    ] {
        assert!(found.contains(expected), "{expected:?} is not in {found}");
    }
}

fn schematic(version: i32) -> Vec<u8> {
    // A floor of stone with a sign and a stair on it.
    let (width, length) = (5_i16, 5_i16);
    let palette = compound! {
        "minecraft:air" => 0,
        "minecraft:stone" => 1,
        "minecraft:oak_sign[rotation=4]" => 2,
        "minecraft:tuff_stairs[facing=east]" => 3,
    };
    let mut data = vec![1_i8; 25];
    data.resize(50, 0);
    data[25] = 2;
    data[26] = 3;
    let lines = List::String(vec!["[lobby]".into(), "".into()]);
    let text = compound! { "front_text" => compound! { "messages" => lines } };
    let pos = Value::IntArray(vec![0, 1, 0]);
    let mut root = compound! {
        "Version" => version,
        "Width" => width, "Height" => 2_i16, "Length" => length,
    };
    if version == 3 {
        let mut entity = compound! { "Id" => "minecraft:sign", "Pos" => pos };
        entity.insert("Data", text);
        let blocks = compound! {
            "Palette" => palette,
            "Data" => Value::ByteArray(data),
            "BlockEntities" => List::Compound(vec![entity]),
        };
        root.insert("Blocks", blocks);
        root = compound! { "Schematic" => root };
    } else {
        let mut entity = text;
        entity.insert("Pos", pos);
        root.insert("Palette", palette);
        root.insert("BlockData", Value::ByteArray(data));
        root.insert("BlockEntities", List::Compound(vec![entity]));
    }
    packed(&root, true)
}

#[test]
fn sponge_schematics_of_both_versions_are_read() {
    for version in [2, 3] {
        let source = schem::read(&schematic(version)).unwrap();
        assert_eq!(source.signs.len(), 1, "version {version}");
        let sign = &source.signs[0];
        assert_eq!((sign.lines[0].as_str(), sign.yaw), ("[lobby]", 90.0));
        assert_eq!(
            source.blocks.get(BlockPos::new(-2, 40, -2)),
            BlockState::STONE
        );
        assert_eq!(sign.pos, BlockPos::new(-2, 41, -2));
        let stairs = source.blocks.get(BlockPos::new(-1, 41, -2));
        assert_eq!(stairs.to_kind(), BlockKind::AndesiteStairs);
        assert_eq!(source.replaced.len(), 1);

        let folder = Folder::new(&format!("schem{version}"));
        std::fs::write(folder.0.join("hall.schem"), schematic(version)).unwrap();
        let report =
            library::load_entry(&folder.0, "hall.schem", &Generators::default(), "lobby").unwrap();
        assert!(report.lobby.is_some(), "{}", text(&report));
    }
    let whole = schematic(2);
    assert!(schem::read(&whole[..whole.len() / 2]).is_err());
    let huge =
        compound! { "Version" => 2, "Width" => -1_i16, "Height" => -1_i16, "Length" => -1_i16 };
    assert!(schem::read(&packed(&huge, true)).is_err());
}

/// The files of a small map with this `map.toml`.
fn with_settings(text: &str) -> Report {
    let mut files = fixture("new");
    files.insert("map.toml".into(), text.as_bytes().to_vec());
    load(files)
}

#[test]
fn a_new_map_toml_lists_every_setting_with_its_value() {
    let folder = Folder::new("settings");
    folder.put("fine", &fixture("new"));
    let rates = Generators {
        iron_ticks: 33,
        ..Default::default()
    };
    library::load_entry(&folder.0, "fine", &rates, "lobby").unwrap();
    let written = std::fs::read_to_string(folder.0.join("fine/map.toml")).unwrap();
    let table: toml::Table = written.parse().unwrap();
    let section: Generators = table["generators"].clone().try_into().unwrap();
    assert_eq!(section, rates);
    let own = table["generators"].as_table().unwrap();
    assert_eq!(own.len(), rates.ranges().len());
    let keep: meta::Protection = table["protection"].clone().try_into().unwrap();
    assert_eq!(keep, meta::Protection::default());
    assert_eq!(table["protection"].as_table().unwrap().len(), 6);
    assert!(written.contains("# Tiers II and III"), "{written}");
    let report = library::load_entry(&folder.0, "fine", &rates, "lobby").unwrap();
    assert!(report.findings.0.is_empty(), "{}", text(&report));

    // The included maps have the same lines.
    for map in arenas() {
        let lines = toml::Table::try_from(Generators::default()).unwrap();
        assert_eq!(map.rates, lines, "{}", map.name);
    }
}

#[test]
fn a_wrong_line_of_a_map_is_named_and_the_others_still_count() {
    let report = with_settings(
        "colour = 1\n[protection]\nspawn = 99\nshop = 0\n\
         [generators]\niron_ticks = 0\ngold_ticks = 7\ngold_tick = 3\niron_limit = \"many\"\n",
    );
    let said = text(&report);
    for part in [
        "no setting called colour",
        "protection.spawn is not used: must be from 0 to 32, not 99",
        "generators.iron_ticks is not used: must be from 1",
        "generators.gold_tick is not used: unknown field",
        "generators.iron_limit is not used: invalid type",
    ] {
        assert!(said.contains(part), "{part} in {said}");
    }
    let map = report.map.expect("it can be played");
    assert_eq!(map.rates.len(), 1);
    assert_eq!(map.rates["gold_ticks"].as_integer(), Some(7));
    let radius = |at| map.zones.iter().find(|zone| zone.at == at).unwrap().radius;
    assert_eq!(radius(map.bases[0].shop), 0);
    assert_eq!(radius(map.bases[0].forge), 5);
}

#[test]
fn the_area_around_a_spawn_is_protected_but_a_bed_can_be_covered() {
    for map in arenas() {
        for base in &map.bases {
            let name = format!("{} {}", map.name, base.name());
            let spawn = BlockPos::from(DVec3::from(base.spawn));
            let beside = |pos: BlockPos, x, y, z| BlockPos::new(pos.x + x, pos.y + y, pos.z + z);
            assert!(map.is_protected(spawn), "{name}");
            assert!(map.is_protected(beside(base.forge, 1, 2, 0)), "{name}");
            for bed in base.bed_blocks() {
                for (x, y, z) in (-2..=2)
                    .flat_map(|x| (0..=2).flat_map(move |y| (-2..=2).map(move |z| (x, y, z))))
                {
                    let pos = beside(bed, x, y, z);
                    assert!(!map.is_protected(pos), "{name} {pos:?}");
                }
            }
        }
    }
}

#[test]
fn two_maps_at_once_keep_their_own_areas_and_speeds() {
    let mut app = setup(true);
    let [slow, fast] = ["iron_ticks = 40", "iron_ticks = 5"].map(|line| {
        let spawn = if line.ends_with("40") { 0 } else { 6 };
        let text = format!("[protection]\nspawn = {spawn}\n[generators]\nteam_{line}\n");
        let mut map = Map::clone(&with_settings(&text).map.unwrap());
        map.name = line.replace(" = ", "_");
        Arc::new(map)
    });
    let mut clients = Vec::new();
    let mut ids = Vec::new();
    for (map, names) in [(&slow, ["Ann", "Ben"]), (&fast, ["Cat", "Dan"])] {
        app.world_mut().resource_mut::<Maps>().0 = vec![map.clone()];
        let players = names.map(|name| connect(&mut app, name));
        for (entity, mut client) in players {
            queue(&mut client, Mode::FourVsFour);
            clients.push((entity, client));
        }
        tick(&mut app, START_DELAY + 5);
        ids.push(player(&app, clients.last().unwrap().0).seat().unwrap().id);
    }
    assert_ne!(ids[0], ids[1]);
    let made = |app: &mut App, id| {
        let world = app.world_mut();
        let mut drops = world.query::<(&crate::game::drops::Drop, &valence::entity::item::Stack)>();
        let own = drops.iter(world).filter(|(drop, _)| drop.id == id);
        let iron = own.filter(|(_, stack)| stack.0.item == ItemKind::IronIngot);
        iron.map(|(_, stack)| i32::from(stack.0.count)).sum::<i32>()
    };
    let before = [made(&mut app, ids[0]), made(&mut app, ids[1])];
    tick(&mut app, 80);
    let grown = [0, 1].map(|n| made(&mut app, ids[n]) - before[n]);
    assert!((3..=6).contains(&grown[0]), "{grown:?}");
    assert!((28..=36).contains(&grown[1]), "{grown:?}");
    let near = |app: &App, n: usize| {
        let game = app
            .world()
            .get::<crate::game::matches::Match>(ids[n])
            .unwrap();
        let base = &game.map.bases[0];
        let spawn = DVec3::from(base.spawn);
        // On the side away from the bed, around which it is open.
        let away = (spawn - arena::feet(base.bed.foot)).normalize() * 5.5;
        let place = BlockPos::from(spawn + DVec3::new(away.x, 0.0, away.z));
        crate::game::blocks::is_protected(game, place)
    };
    assert_eq!([near(&app, 0), near(&app, 1)], [false, true]);
}
