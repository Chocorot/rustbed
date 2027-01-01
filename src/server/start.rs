//! Start-up. Rustbed is a mode that a Rustgate loader starts. Started by hand it runs
//! a loader inside itself, so that one program is a whole server.

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use rustgate::args::{self, Invocation};
use rustgate::console::Console;
use rustgate::gate::Closing;
use rustgate::settings::{Settings as Loading, Social};
use rustgate::{logging, restart, window, Loader};
use rustgate_sdk::link::ENV_LINK;
use rustgate_sdk::{Extension, LinkTo, Start};
use valence::prelude::*;

use super::admin::HostPlugin;
use super::config_file::{self, Config};
use super::folder::{DataDir, SETTINGS_NAME};
use crate::arena::Mode;
use crate::config::{Say, Store};
use crate::game::bots::{self, plain_feed::SERVICE};
use crate::{game, maps};

/// What the loader and other modes call Rustbed.
pub const ID: &str = "rustbed";

/// What Rustbed says about itself to a loader.
pub fn extension() -> Extension {
    Extension::new(ID, "Bed Wars")
        .about("Guard your bed and break the others")
        .version(env!("CARGO_PKG_VERSION"))
        .offers(SERVICE)
}

/// The program.
pub fn main() -> ExitCode {
    let asked = env::args().nth(1).is_some_and(|word| word == "--manifest");
    if asked || env::var_os(ENV_LINK).is_some() {
        return extension().run(|app, start| furnish(app, start, false));
    }
    match args::parse(env::args_os().skip(1)) {
        Ok(Invocation::Run(folder)) => run(folder),
        Ok(Invocation::Help) => {
            let about = "Rustbed, a Bed Wars server for Minecraft Java Edition.";
            let files = "The settings are in config.toml and gameplay.toml in that folder.";
            println!("{}", args::help("rustbed", about, files));
            ExitCode::SUCCESS
        }
        Ok(Invocation::Version) => {
            println!(
                "rustbed {} (Minecraft Java {})",
                env!("CARGO_PKG_VERSION"),
                rustgate::releases()
            );
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

/// The settings, or every mistake in them as one text.
fn read(dir: &DataDir) -> Result<Config, String> {
    config_file::read(dir).map_err(|errors| {
        format!(
            "Rustbed cannot start with these settings, in {}:\n{}",
            dir.root().display(),
            errors.join("\n")
        )
    })
}

/// Puts the game into an app. `alone` is for a server without other modes, whose
/// `config.toml` also has what the loader needs.
pub fn furnish(app: &mut App, start: &mut Start, alone: bool) -> Result<(), String> {
    let dir = DataDir::new(start.folder.root().to_owned());
    if !alone {
        let made = dir.prepare(false)?;
        if !made.is_empty() {
            tracing::info!("Created {}", made.join(", "));
        }
    }
    let config = read(&dir)?;
    for warning in &config.warnings {
        tracing::warn!("{warning}");
    }
    if !alone && config.settings.speaks_for_the_server() {
        tracing::warn!(
            "address, motd, max_players, skins and admins in {SETTINGS_NAME} do nothing here. \
             They are in rustgate.toml."
        );
    }
    Mode::install(&config.modes);
    app.insert_resource(maps::MapsDir(dir.maps()))
        .insert_resource(config.settings)
        .insert_resource(config.gameplay)
        .insert_resource(Store(Arc::new(config.shop)))
        .insert_resource(config.menus)
        .insert_resource(config.texts)
        .insert_resource(config.sounds)
        .insert_resource(config.visuals)
        .insert_resource(config.rewards)
        .insert_resource(dir)
        .add_plugins((game::GamePlugin, maps::HostedMaps, HostPlugin));
    bots::feed::offer(app, start)
}

/// What the files of Rustbed say to the loader inside it.
pub fn loading(config: &Config) -> Loading {
    let settings = &config.settings;
    let social = &config.gameplay.social;
    let seconds = |ticks: i64| u64::try_from(ticks.max(0)).unwrap_or(0).div_ceil(20);
    // The loader fills these in.
    let chat = [
        ("name", &"{name}" as &dyn std::fmt::Display),
        ("message", &"{message}"),
    ];
    Loading {
        address: env::var("RUSTBED_ADDR").unwrap_or_else(|_| settings.address.clone()),
        name: config.texts.say(Say::Name, &[]),
        motd: settings.motd.clone(),
        max_players: settings.max_players,
        skins: settings.skins,
        admins: settings.admins.clone(),
        entry: ID.into(),
        hub: String::new(),
        disabled: Vec::new(),
        social: Social {
            party_players: social.party_players,
            party_invite_seconds: seconds(social.party_invite_ticks),
            party_away_seconds: seconds(social.party_away_ticks),
            party_chat: config.texts.say(Say::ChatParty, &chat),
            friends: social.friends,
            friend_requests: social.friend_requests,
            friend_request_seconds: seconds(social.friend_request_ticks),
        },
    }
}

/// Runs a whole server with its data in `folder`, or next to the program.
fn run(folder: Option<PathBuf>) -> ExitCode {
    // Asked now, because an update may take the file away while this runs.
    let program = env::current_exe();
    let ready = DataDir::resolve(folder)
        .map_err(|error| format!("Cannot find the data folder: {error}."))
        .and_then(|dir| {
            let made = dir.prepare(true)?;
            // Before the log, which a second server would otherwise move away.
            let lock = dir.folder().lock("Rustbed")?;
            logging::init(&dir.logs())
                .map_err(|error| format!("Cannot write the log: {error}."))?;
            Ok((dir, made, lock))
        });
    let (dir, made, lock) = match ready {
        Ok(ready) => ready,
        Err(message) => {
            eprintln!("{message}");
            window::hold();
            return ExitCode::FAILURE;
        }
    };
    tracing::info!("Data folder: {}", dir.root().display());
    if !made.is_empty() {
        tracing::info!("Created {}", made.join(", "));
    }
    match host(&dir) {
        Ok((closing, console)) => {
            tracing::info!("Stopped.");
            // The next server needs the folder.
            drop(lock);
            restart::finish(closing, program, &console)
        }
        Err(message) => {
            tracing::error!("{message}");
            window::hold();
            ExitCode::FAILURE
        }
    }
}

/// Runs the loader and the game until they stop, and says whether to start again.
/// The console goes on reading, so it is handed back.
fn host(dir: &DataDir) -> Result<(Closing, Console), String> {
    let settings = loading(&read(dir)?);
    let development = rustgate::development("RUSTBED_DEV", &settings.address)?;
    let console = Console::listen().map_err(|error| format!("Cannot listen: {error}."))?;
    let files = dir.clone();
    let running = Loader {
        folder: dir.folder(),
        settings,
        // The game reads the same files right after this, and names the warnings.
        reread: Box::new(move || Ok((loading(&config_file::read(&files)?), Vec::new()))),
        development,
        built_in: vec![extension().manifest().clone()],
        console: console.clone(),
    }
    .start()?;
    rustgate::announce("Rustbed", running.address, SETTINGS_NAME);
    let link = LinkTo {
        address: running.link,
        token: running.token.clone(),
        folder: dir.root().to_owned(),
    };
    extension().connect(link, |app, start| furnish(app, start, true))?;
    Ok((running.wait(), console))
}
