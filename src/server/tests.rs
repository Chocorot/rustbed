//! What the tests of hosting share, and the tests of the files and commands.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use valence::protocol::packets::play::{DisconnectS2c, GameMessageS2c};

use super::admin::HostPlugin;
use super::start::loading;
use super::{config_file, DataDir, Saver};
use crate::config::{
    Cue, Currency, Moment, Rewards, Shop, Sounds, Store, Visuals, SHOP_FILE, TEXTS_FILE,
};
use crate::game::signals::{MatchStarted, Stopping};
use crate::game::support::*;

/// An empty folder that is removed after the test.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("rustbed-{}-{name}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn dir(&self) -> DataDir {
        DataDir::new(self.0.clone())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_first_start_makes_the_folder_and_later_ones_keep_edits() {
    let scratch = Scratch::new("first");
    let dir = scratch.dir();
    let made = dir.prepare(true).unwrap();
    assert_eq!(made.len(), 13, "{made:?}");
    for folder in [dir.maps(), dir.players(), dir.matches(), dir.logs()] {
        assert!(folder.is_dir());
    }
    let config = config_file::read(&dir).unwrap();
    assert_eq!(config.settings, Settings::default());
    assert_eq!(config.gameplay, Gameplay::default());
    assert_eq!(config.shop, Shop::default());
    assert!(config.warnings.is_empty(), "{:?}", config.warnings);

    let lock = || dir.folder().lock("Rustbed");
    let held = lock().unwrap();
    assert!(lock().unwrap_err().contains("already running"));
    drop(held);
    drop(lock().unwrap());

    fs::write(dir.file("config.toml"), "motd = \"Mine\"\n").unwrap();
    assert_eq!(dir.prepare(true).unwrap(), Vec::<String>::new());
    let settings = config_file::read(&dir).unwrap().settings;
    assert_eq!(
        (settings.motd.as_str(), settings.max_players),
        ("Mine", 128)
    );
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_written_is_explained() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("locked");
    let locked = scratch.path().join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
    // The superuser writes anywhere.
    if fs::write(locked.join("probe"), "").is_err() {
        let refusal = DataDir::new(locked).prepare(true).unwrap_err();
        assert!(refusal.contains("--dir"), "{refusal}");
    }
}

#[test]
fn an_old_default_file_is_renewed_and_an_edited_one_is_kept() {
    let scratch = Scratch::new("renew");
    let dir = scratch.dir();
    dir.prepare(true).unwrap();
    // As the first version with this file wrote it.
    let old = include_str!("tests/old_texts.toml");
    fs::write(dir.file("texts.toml"), old).unwrap();
    let made = dir.prepare(true).unwrap();
    assert!(
        matches!(&made[..], [name] if name.starts_with("texts.toml (")),
        "{made:?}"
    );
    let now = fs::read_to_string(dir.file("texts.toml")).unwrap();
    assert_eq!(now, TEXTS_FILE);
    assert_eq!(dir.prepare(true).unwrap(), Vec::<String>::new());

    let edited = old.replace("VICTORY", "WELL DONE");
    fs::write(dir.file("texts.toml"), &edited).unwrap();
    assert_eq!(dir.prepare(true).unwrap(), Vec::<String>::new());
    assert_eq!(fs::read_to_string(dir.file("texts.toml")).unwrap(), edited);
    // It still has titles that are gone.
    config_file::read(&dir).unwrap();
}

/// The errors of one file, the other one being fine.
fn errors(name: &str, text: &str) -> String {
    let scratch = Scratch::new("errors");
    let dir = scratch.dir();
    dir.prepare(true).unwrap();
    fs::write(dir.file(name), text).unwrap();
    config_file::read(&dir).unwrap_err().join("\n")
}

#[test]
fn mistakes_name_the_file_and_the_line() {
    for (name, text, expected) in [
        (
            "config.toml",
            "motd = \"a\"\nmax_players = 0",
            "line 2: max_players",
        ),
        ("config.toml", "\nmax_player = 3", "line 2"),
        ("config.toml", "max_players = \"ten\"", "line 1"),
        ("config.toml", "address = \"localhost\"", "line 1: address"),
        ("config.toml", "countdown_seconds = -1", "line 1"),
        (
            "config.toml",
            "[minimum_players]\nbedwars_eight_one = 9",
            "line 2: minimum_players.bedwars_eight_one",
        ),
        (
            "gameplay.toml",
            "[combat]\nhealth = nan",
            "line 2: combat.health",
        ),
        (
            "gameplay.toml",
            "[combat]\nhurt_ticks = -5",
            "line 2: combat.hurt_ticks",
        ),
        ("gameplay.toml", "[generators]\niron_ticks = 0", "line 2"),
        ("shop.toml", "\ntrap_prices = [\"200 iron\"]", "line 2"),
        (
            "shop.toml",
            "[[category]]\nid = \"a\"\nname = \"A\"\nicon = \"nothing\"",
            "line 4: category.0.icon",
        ),
        (
            "gameplay.toml",
            "[[timeline.events]]\nat_seconds = -1\nstep = \"time_up\"",
            "line 2: timeline.events.0.at_seconds",
        ),
        ("gameplay.toml", "[combat\n", "line 1"),
        (
            "config.toml",
            "[minimum_players]\n4v4 = 9",
            "line 2: minimum_players.4v4",
        ),
        (
            "modes.toml",
            "[[mode]]\nid = \"a\"\nname = \"A\"\nteams = 9\nplayers = 1",
            "line 4: mode.0.teams",
        ),
        (
            "gameplay.toml",
            "[bases]\ntrap_range = 0.0",
            "line 2: bases.trap_range",
        ),
        (
            "gameplay.toml",
            "[items]\nstored_by_punch = [\"iron_ingot\", \"gold\"]",
            "line 2: items.stored_by_punch.1",
        ),
        ("sounds.toml", "\nwin = \"loud\"", "line 2: win"),
        ("effects.toml", "\nbed = [\"loud\"]", "line 2: bed"),
        (
            "menus.toml",
            "[play]\nrows = 1\n[[play.item]]\nslot = 9\nicon = \"dirt\"\nname = \"a\"",
            "line 4: play.item.0.slot",
        ),
        (
            "rewards.toml",
            "[xp]\nkill = 5\nbead = 3",
            "line 3: xp.bead",
        ),
        (
            "texts.toml",
            "[messages]\nrejoined = \"{playr} is back\"",
            "line 2: messages.rejoined",
        ),
        (
            "texts.toml",
            "[titles]\ndraw = [\"a\",\n\"{b}\"]",
            "line 3: titles.draw.1",
        ),
    ] {
        let found = errors(name, text);
        assert!(found.starts_with(name), "{text:?} gave {found}");
        assert!(found.contains(expected), "{text:?} gave {found}");
    }
}

#[test]
fn prices_of_an_older_version_move_to_the_shop() {
    let scratch = Scratch::new("warning");
    let dir = scratch.dir();
    let text = "[prices]\nwool = { currency = \"gold\", amount = 1 }";
    fs::write(dir.file("gameplay.toml"), format!("\u{feff}{text}")).unwrap();
    let made = dir.prepare(true).unwrap();
    assert!(
        made.contains(&"shop.toml (with 1 changed prices from gameplay.toml)".to_owned()),
        "{made:?}"
    );
    let config = config_file::read(&dir).unwrap();
    let price = config.shop.items[0].costs[0].price;
    assert_eq!((price.currency, price.amount), (Currency::Gold, 1));
    // What is left there does nothing, which is only a warning.
    assert_eq!(config.warnings.len(), 1);
    assert!(config.warnings[0].starts_with("gameplay.toml line 1: prices"));

    // With a mistake there, the shop waits for its correction.
    let scratch = Scratch::new("broken");
    let dir = scratch.dir();
    fs::write(dir.file("gameplay.toml"), "[prices]\nwool = 3").unwrap();
    dir.prepare(true).unwrap();
    assert!(!dir.file("shop.toml").exists());
    let errors = config_file::read(&dir).unwrap_err();
    assert!(errors[0].starts_with("gameplay.toml line 2"), "{errors:?}");
}

/// A game with the hosting commands, as a real server has them.
pub fn host(scratch: &Scratch) -> App {
    let dir = scratch.dir();
    dir.prepare(true).unwrap();
    let mut app = setup(true);
    app.insert_resource(dir)
        .insert_resource(Saver::start().unwrap())
        .add_plugins(HostPlugin);
    app
}

/// Types a line into the console. The loader keeps some for itself and tells the
/// game what comes of it.
pub fn run(app: &mut App, line: &str) {
    match line.split_once(' ') {
        Some(("op", name)) => make_admin(app, name),
        _ if line == "reload" => hear(app, ToExtension::Reload { by: None }),
        _ => hear(app, ToExtension::Console { line: line.into() }),
    }
    tick(app, 2);
}

/// The reason a client was disconnected for, and its chat lines.
pub fn told(client: &mut MockClientHelper) -> Vec<String> {
    let frames = client.collect_received().0;
    client.clear_received();
    frames
        .iter()
        .filter_map(|frame| match frame.id {
            DisconnectS2c::ID => {
                let packet = frame.decode::<DisconnectS2c>().unwrap();
                Some(packet.reason.to_legacy_lossy())
            }
            GameMessageS2c::ID => {
                let packet = frame.decode::<GameMessageS2c>().unwrap();
                Some(packet.chat.to_legacy_lossy())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn reload_applies_a_good_file_and_refuses_a_bad_one() {
    let scratch = Scratch::new("reload");
    let mut app = host(&scratch);
    tick(&mut app, 1);
    let config = scratch.path().join("config.toml");
    fs::write(&config, "motd = \"New\"\nmax_players = 4").unwrap();
    let prices = SHOP_FILE.replacen("price = \"4 iron\"", "price = \"2 gold\"", 1);
    fs::write(scratch.path().join("shop.toml"), prices).unwrap();
    let texts = "name = \"Mine\"\n[messages]\njoined_lobby = \"Hi {player}\"\nleft_server = \"\"";
    fs::write(scratch.path().join("texts.toml"), texts).unwrap();
    fs::write(scratch.path().join("sounds.toml"), "win = \"\"").unwrap();
    fs::write(scratch.path().join("effects.toml"), "final_kill = []").unwrap();
    fs::write(scratch.path().join("rewards.toml"), "level_costs = [7]").unwrap();
    run(&mut app, "reload");
    assert_eq!(app.world().resource::<Sounds>().get(Cue::Win), None);
    let visuals = app.world().resource::<Visuals>();
    assert!(visuals.get(Moment::FinalKill).is_empty());
    assert_eq!(app.world().resource::<Rewards>().level(8), (2, 1));
    let (_, mut one) = connect(&mut app, "One");
    let (two, _) = connect(&mut app, "Two");
    tick(&mut app, 2);
    assert!(said(&mut one).contains(&"Hi Two".to_owned()));
    app.world_mut().entity_mut(two).insert(Despawned);
    tick(&mut app, 2);
    assert!(said(&mut one).is_empty(), "an empty text is not sent");
    let wool = |app: &App| {
        let shop = &app.world().resource::<Store>().0;
        shop.items[0].costs[0].price.currency
    };
    assert_eq!(wool(&app), Currency::Gold);
    assert_eq!(app.world().resource::<Settings>().motd, "New");

    // A mistake in one file keeps all of them as they were.
    fs::write(&config, "motd = \"Newer\"\nmax_players = 0").unwrap();
    fs::write(scratch.path().join("shop.toml"), SHOP_FILE).unwrap();
    run(&mut app, "reload");
    assert_eq!(wool(&app), Currency::Gold);
    assert_eq!(app.world().resource::<Settings>().motd, "New");
}

#[test]
fn a_server_of_its_own_tells_the_loader_what_its_files_say() {
    let scratch = Scratch::new("loading");
    let dir = scratch.dir();
    dir.prepare(true).unwrap();
    let asked = || loading(&config_file::read(&dir).unwrap());
    let usual = asked();
    assert!(usual.mistakes().is_empty(), "{:?}", usual.mistakes());
    assert_eq!((usual.entry.as_str(), usual.hub()), ("rustbed", "rustbed"));
    let social = &usual.social;
    assert_eq!(
        (social.party_invite_seconds, social.party_away_seconds),
        (60, 300)
    );
    for part in ["{name}", "{message}"] {
        assert!(social.party_chat.contains(part), "{}", social.party_chat);
    }

    let config = "motd = \"New\"\nmax_players = 4\nadmins = [\"Boss\"]";
    fs::write(dir.file("config.toml"), config).unwrap();
    fs::write(dir.file("texts.toml"), "name = \"Mine\"").unwrap();
    let new = asked();
    assert_eq!((new.name.as_str(), new.motd.as_str()), ("Mine", "New"));
    assert_eq!(
        (new.max_players, &new.admins[..]),
        (4, &["Boss".into()][..])
    );
}

#[test]
fn a_mode_of_a_loader_gets_no_settings_of_the_server() {
    let scratch = Scratch::new("mode");
    let dir = scratch.dir();
    dir.prepare(false).unwrap();
    assert!(!dir.logs().exists());
    let text = fs::read_to_string(dir.file("config.toml")).unwrap();
    for setting in ["address =", "motd =", "max_players =", "admins ="] {
        assert!(!text.contains(setting), "{text}");
    }
    let settings = config_file::read(&dir).unwrap().settings;
    assert_eq!(settings, Settings::default());
    assert!(!settings.speaks_for_the_server());
}

#[test]
fn start_skips_the_waiting_even_for_one() {
    let scratch = Scratch::new("start");
    let mut app = host(&scratch);
    app.insert_resource(crate::game::Development(false));
    record::<MatchStarted>(&mut app);
    let (_, mut one) = connect(&mut app, "One");
    queue(&mut one, Mode::Solo);
    tick(&mut app, 3);
    assert!(!round(&app, Mode::Solo).playing());
    run(&mut app, "start bedwars_eight_one");
    tick(&mut app, 3);
    assert!(round(&app, Mode::Solo).playing());
    assert_eq!(recorded::<MatchStarted>(&app).len(), 1);
}

#[test]
fn the_matches_are_listed_with_their_numbers() {
    let scratch = Scratch::new("matches");
    let mut app = host(&scratch);
    let (_, mut boss) = connect(&mut app, "Boss");
    make_admin(&mut app, "Boss");
    tick(&mut app, 2);
    said(&mut boss);
    command(&mut boss, "matches");
    tick(&mut app, 2);
    assert_eq!(said(&mut boss), ["§7No match is open."]);
    queue(&mut boss, Mode::Solo);
    tick(&mut app, 3);
    said(&mut boss);
    command(&mut boss, "matches");
    tick(&mut app, 2);
    let number = match_of(&app, Mode::Solo).index();
    let lines = said(&mut boss);
    let listed = |line: &String| {
        line.starts_with(&format!("§7#{number} Solo on ")) && line.ends_with("1 players. Boss")
    };
    assert!(lines.iter().any(listed), "{lines:?}");
    command(&mut boss, &format!("start #{number}"));
    tick(&mut app, 3);
    assert!(round(&app, Mode::Solo).playing());
}

#[test]
fn a_stop_saves_first_and_then_ends() {
    let scratch = Scratch::new("stop");
    let mut app = host(&scratch);
    record::<Stopping>(&mut app);
    record::<AppExit>(&mut app);
    let (player, _client) = connect(&mut app, "Player");
    tick(&mut app, 2);
    hear(&mut app, ToExtension::Stop { restart: false });
    app.update();
    // Still here, so that modules can save what they know of the player.
    assert_eq!(recorded::<Stopping>(&app).len(), 1);
    assert!(app.world().get::<Client>(player).is_some());
    assert!(recorded::<AppExit>(&app).is_empty());
    // The loader says goodbye to the players after this.
    tick(&mut app, 3);
    assert_eq!(recorded::<Stopping>(&app).len(), 1);
    assert!(!recorded::<AppExit>(&app).is_empty());
}
