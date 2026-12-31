//! What the tests of hosting share, and the tests of the files and commands.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Sender;

use valence::protocol::packets::play::{DisconnectS2c, GameMessageS2c};

use super::admin::{Host, HostPlugin};
use super::args::{self, Invocation};
use super::console::{Console, Input};
use super::gate::{self, Closing};
use super::{config_file, DataDir, Gate, Saver};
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
fn options_are_read_and_unknown_ones_refused() {
    let parse = |line: &str| args::parse(line.split_whitespace().map(Into::into));
    assert_eq!(parse(""), Ok(Invocation::Run(None)));
    let run = Ok(Invocation::Run(Some("here".into())));
    assert_eq!(parse("--dir here"), run);
    assert_eq!(parse("--dir=here"), run);
    assert_eq!(parse("--help"), Ok(Invocation::Help));
    assert_eq!(parse("--version"), Ok(Invocation::Version));
    assert!(parse("--dir").unwrap_err().contains("folder"));
    assert!(parse("--port 1").unwrap_err().contains("--port"));
}

#[test]
fn the_first_start_makes_the_folder_and_later_ones_keep_edits() {
    let scratch = Scratch::new("first");
    let dir = scratch.dir();
    let made = dir.prepare().unwrap();
    assert_eq!(made.len(), 13, "{made:?}");
    for folder in [dir.maps(), dir.players(), dir.matches(), dir.logs()] {
        assert!(folder.is_dir());
    }
    let config = config_file::read(&dir).unwrap();
    assert_eq!(config.settings, Settings::default());
    assert_eq!(config.gameplay, Gameplay::default());
    assert_eq!(config.shop, Shop::default());
    assert!(config.warnings.is_empty(), "{:?}", config.warnings);

    let lock = dir.lock().unwrap();
    assert!(dir.lock().unwrap_err().contains("already running"));
    drop(lock);
    drop(dir.lock().unwrap());

    fs::write(dir.file("config.toml"), "motd = \"Mine\"\n").unwrap();
    assert_eq!(dir.prepare().unwrap(), Vec::<String>::new());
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
        let refusal = DataDir::new(locked).prepare().unwrap_err();
        assert!(refusal.contains("--dir"), "{refusal}");
    }
}

#[test]
fn an_old_default_file_is_renewed_and_an_edited_one_is_kept() {
    let scratch = Scratch::new("renew");
    let dir = scratch.dir();
    dir.prepare().unwrap();
    // As the first version with this file wrote it.
    let old = include_str!("tests/old_texts.toml");
    fs::write(dir.file("texts.toml"), old).unwrap();
    let made = dir.prepare().unwrap();
    assert!(
        matches!(&made[..], [name] if name.starts_with("texts.toml (")),
        "{made:?}"
    );
    let now = fs::read_to_string(dir.file("texts.toml")).unwrap();
    assert_eq!(now, TEXTS_FILE);
    assert_eq!(dir.prepare().unwrap(), Vec::<String>::new());

    let edited = old.replace("VICTORY", "WELL DONE");
    fs::write(dir.file("texts.toml"), &edited).unwrap();
    assert_eq!(dir.prepare().unwrap(), Vec::<String>::new());
    assert_eq!(fs::read_to_string(dir.file("texts.toml")).unwrap(), edited);
    // It still has titles that are gone.
    config_file::read(&dir).unwrap();
}

/// The errors of one file, the other one being fine.
fn errors(name: &str, text: &str) -> String {
    let scratch = Scratch::new("errors");
    let dir = scratch.dir();
    dir.prepare().unwrap();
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
    let made = dir.prepare().unwrap();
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
    dir.prepare().unwrap();
    assert!(!dir.file("shop.toml").exists());
    let errors = config_file::read(&dir).unwrap_err();
    assert!(errors[0].starts_with("gameplay.toml line 2"), "{errors:?}");
}

/// A game with the hosting commands, as a real server has them.
pub fn host(scratch: &Scratch) -> (App, Sender<Input>, Gate) {
    let dir = scratch.dir();
    dir.prepare().unwrap();
    let mut settings = Settings::default();
    let gate = Gate::new(&settings, true);
    let address = settings.address.parse().unwrap();
    let state = Host::new(&dir, address, None, &mut settings, &gate).unwrap();
    let (typed, console) = Console::channel();
    let mut app = setup(true);
    app.insert_resource(settings)
        .insert_resource(dir)
        .insert_resource(Saver::start().unwrap())
        .insert_resource(gate.clone())
        .insert_resource(console)
        .insert_resource(state)
        .add_plugins(HostPlugin);
    (app, typed, gate)
}

pub fn run(app: &mut App, typed: &Sender<Input>, line: &str) {
    typed.send(Input::Line(line.to_owned())).unwrap();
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
fn bans_are_kept_and_ops_become_admins() {
    let scratch = Scratch::new("bans");
    let (mut app, typed, gate) = host(&scratch);
    let (boss, mut boss_client) = connect(&mut app, "Boss");
    let (other, mut other_client) = connect(&mut app, "Other");
    tick(&mut app, 2);
    told(&mut boss_client);
    told(&mut other_client);

    run(&mut app, &typed, "op boss");
    command(&mut boss_client, "say hello there");
    tick(&mut app, 2);
    let heard = told(&mut other_client);
    assert!(
        heard.contains(&"[Boss] hello there".to_owned()),
        "{heard:?}"
    );

    run(&mut app, &typed, "/ban other griefing the beds");
    let reason = told(&mut other_client);
    let expected = "You are banned from this server: griefing the beds";
    assert!(reason.contains(&expected.to_owned()), "{reason:?}");
    assert!(app.world().get::<Client>(other).is_none());
    assert!(app.world().get::<Client>(boss).is_some());
    assert_eq!(gate.bans()[0].name, "Other");

    // A new server in the same folder still knows both.
    app.world().resource::<Saver>().flush();
    let (mut again, _, gate) = host(&scratch);
    assert_eq!(gate.bans()[0].reason, "griefing the beds");
    assert_eq!(again.world().resource::<Settings>().admins, ["Boss"]);
    again.update();
}

#[test]
fn an_op_makes_others_ops_in_chat() {
    let scratch = Scratch::new("ops");
    let (mut app, typed, _) = host(&scratch);
    let (_, mut boss) = connect(&mut app, "Boss");
    let (_, mut friend) = connect(&mut app, "Friend");
    let admins = |app: &App| app.world().resource::<Settings>().admins.clone();

    command(&mut friend, "op Friend");
    tick(&mut app, 2);
    assert!(admins(&app).is_empty(), "anyone could become an op");

    run(&mut app, &typed, "op Boss");
    run(&mut app, &typed, "op not-a-name!");
    assert_eq!(admins(&app), ["Boss"]);
    told(&mut friend);
    command(&mut boss, "op friend");
    tick(&mut app, 2);
    assert_eq!(admins(&app), ["Boss", "Friend"]);
    let heard = told(&mut friend);
    assert!(
        heard.iter().any(|line| line.contains("now an admin")),
        "{heard:?}"
    );

    command(&mut friend, "deop Boss");
    tick(&mut app, 2);
    assert_eq!(admins(&app), ["Friend"]);
}

#[test]
fn reload_applies_a_good_file_and_refuses_a_bad_one() {
    let scratch = Scratch::new("reload");
    let (mut app, typed, gate) = host(&scratch);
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
    run(&mut app, &typed, "reload");
    assert_eq!(gate.name(), "Mine");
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
    assert_eq!((gate.motd().as_str(), gate.max_players()), ("New", 4));
    let shop = &app.world().resource::<Store>().0;
    assert_eq!(shop.items[0].costs[0].price.currency, Currency::Gold);

    fs::write(&config, "motd = \"Newer\"\nmax_players = 0").unwrap();
    run(&mut app, &typed, "reload");
    assert_eq!((gate.motd().as_str(), gate.max_players()), ("New", 4));
}

#[test]
fn start_skips_the_waiting_even_for_one() {
    let scratch = Scratch::new("start");
    let (mut app, typed, _) = host(&scratch);
    app.insert_resource(crate::game::Development(false));
    record::<MatchStarted>(&mut app);
    let (_, mut one) = connect(&mut app, "One");
    queue(&mut one, Mode::Solo);
    tick(&mut app, 3);
    assert!(!round(&app, Mode::Solo).playing());
    run(&mut app, &typed, "start bedwars_eight_one");
    tick(&mut app, 3);
    assert!(round(&app, Mode::Solo).playing());
    assert_eq!(recorded::<MatchStarted>(&app).len(), 1);
}

#[test]
fn a_stop_saves_first_and_then_sends_everyone_away() {
    let scratch = Scratch::new("stop");
    let (mut app, typed, gate) = host(&scratch);
    record::<Stopping>(&mut app);
    record::<AppExit>(&mut app);
    let (player, mut client) = connect(&mut app, "Player");
    tick(&mut app, 2);
    told(&mut client);
    typed.send(Input::Stop).unwrap();
    app.update();
    // Still here, so that modules can save what they know of the player.
    assert_eq!(recorded::<Stopping>(&app).len(), 1);
    assert!(app.world().get::<Client>(player).is_some());
    assert!(gate.refusal().is_some());
    tick(&mut app, 3);
    let reason = told(&mut client);
    assert!(reason.contains(&"The server is stopping.".to_owned()));
    assert!(!recorded::<AppExit>(&app).is_empty());
}

#[test]
fn a_restart_says_so_and_a_stop_during_it_wins() {
    let scratch = Scratch::new("restart");
    let (mut app, typed, gate) = host(&scratch);
    record::<Stopping>(&mut app);
    record::<AppExit>(&mut app);
    let (_, mut boss) = connect(&mut app, "Boss");
    run(&mut app, &typed, "op Boss");
    told(&mut boss);
    command(&mut boss, "restart");
    tick(&mut app, 4);
    let reason = told(&mut boss);
    assert!(reason.contains(&gate::RESTARTING.to_owned()), "{reason:?}");
    assert_eq!(recorded::<Stopping>(&app).len(), 1);
    assert!(!recorded::<AppExit>(&app).is_empty());
    assert_eq!(gate.closing(), Some(Closing::Restart));
    typed.send(Input::Stop).unwrap();
    app.update();
    assert_eq!(gate.closing(), Some(Closing::Stop));
}
