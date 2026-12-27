//! Start-up: the folder, the logs, the files, the network, and then the game
//! until it is stopped.

use std::env::{self, VarError};
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use valence::prelude::*;

use super::admin::{Host, HostPlugin};
use super::console::Console;
use super::folder::SETTINGS_NAME;
use super::gate::Closing;
use super::{config_file, logging, restart, window, DataDir, Gate, Saver};
use crate::arena::Mode;
use crate::config::Say;
use crate::{game, maps, net};

/// Runs a server with its data in `folder`, or next to the program.
pub fn run(folder: Option<PathBuf>) -> ExitCode {
    // Asked now, because an update may take the file away while this runs.
    let program = env::current_exe();
    let ready = DataDir::resolve(folder)
        .map_err(|error| format!("Cannot find the data folder: {error}."))
        .and_then(|dir| {
            let made = dir.prepare()?;
            // Before the log, which a second server would otherwise move away.
            let lock = dir.lock()?;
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
    match host(dir) {
        Ok((Closing::Stop, _)) => ExitCode::SUCCESS,
        Ok((Closing::Restart, console)) => {
            // The next server needs the folder.
            drop(lock);
            let error = match program {
                Ok(program) => match restart::restart(&program, &console) {
                    Ok(code) => return code,
                    Err(error) => error,
                },
                Err(error) => error,
            };
            tracing::error!("Could not start again: {error}. Start Rustbed yourself.");
            window::hold();
            ExitCode::FAILURE
        }
        Err(message) => {
            tracing::error!("{message}");
            window::hold();
            ExitCode::FAILURE
        }
    }
}

/// Runs the game until it closes, and says whether to start again. The console
/// goes on reading, so it is handed back.
fn host(dir: DataDir) -> Result<(Closing, Console), String> {
    let config = config_file::read(&dir).map_err(|errors| {
        let errors = errors.join("\n");
        format!(
            "Rustbed cannot start with these settings, in {}:\n{errors}",
            dir.root().display()
        )
    })?;
    for warning in &config.warnings {
        tracing::warn!("{warning}");
    }
    Mode::install(&config.modes);
    let mut settings = config.settings;
    let address_override = env::var("RUSTBED_ADDR").ok();
    if let Some(address) = &address_override {
        settings.address = address.clone();
    }
    let address: SocketAddr = settings.address.parse().map_err(|_| {
        "RUSTBED_ADDR must be an IP address and port, such as 127.0.0.1:25565.".to_owned()
    })?;
    let development = match env::var("RUSTBED_DEV").as_deref() {
        Ok("1") if address.ip().is_loopback() => true,
        Ok("0") | Err(VarError::NotPresent) => false,
        _ => return Err("RUSTBED_DEV must be 0 or 1 and may only be enabled on loopback.".into()),
    };
    let gate = Gate::new(&settings, net::auth_is_off(address));
    gate.rename(config.texts.say(Say::Name, &[]));
    let state = Host::new(&dir, address, address_override, &mut settings, &gate)?;
    let network = net::Network::bind(address, development)
        .map_err(|error| explain(&error, address, &dir))?
        .with_gate(gate.clone());
    let console = Console::listen().map_err(|error| format!("Cannot listen: {error}."))?;
    let saver = Saver::start().map_err(|error| format!("Cannot save files: {error}."))?;

    tracing::info!("Rustbed | Minecraft Java {} | {address}", net::releases());
    if address.ip().is_loopback() {
        tracing::info!(
            "Only this computer can connect. To let others in, set address = \"0.0.0.0:{}\" \
             in {SETTINGS_NAME}.",
            address.port()
        );
    }
    tracing::info!("Type help for the commands, stop to stop.");
    let maps = maps::MapsDir(dir.maps());
    let exit = App::new()
        .insert_resource(maps)
        .insert_resource(settings)
        .insert_resource(config.gameplay)
        .insert_resource(crate::config::Store(std::sync::Arc::new(config.shop)))
        .insert_resource(config.texts)
        .insert_resource(config.sounds)
        .insert_resource(config.visuals)
        .insert_resource(config.rewards)
        .insert_resource(dir)
        .insert_resource(saver.clone())
        .insert_resource(gate.clone())
        .insert_resource(console.clone())
        .insert_resource(state)
        .add_plugins(
            DefaultPlugins
                .build()
                .disable::<valence::network::NetworkPlugin>()
                .disable::<valence::log::LogPlugin>(),
        )
        .add_plugins(network)
        .add_plugins(game::GamePlugin { development })
        .add_plugins(maps::HostedMaps)
        .add_plugins(HostPlugin)
        .run();
    saver.flush();
    tracing::info!("Stopped.");
    match exit {
        AppExit::Success => Ok((gate.closing().unwrap_or(Closing::Stop), console)),
        AppExit::Error(code) => Err(format!("The game ended with error {code}.")),
    }
}

/// What to do about a port that cannot be opened.
fn explain(error: &anyhow::Error, address: SocketAddr, dir: &DataDir) -> String {
    let file = dir.file(SETTINGS_NAME);
    let file = file.display();
    let kind = error
        .downcast_ref::<std::io::Error>()
        .map(std::io::Error::kind);
    let advice = match kind {
        Some(ErrorKind::AddrInUse) => format!(
            "Port {} is in use, perhaps by a server that still runs. Stop it, or change \
             address in {file}.",
            address.port()
        ),
        Some(ErrorKind::AddrNotAvailable) => format!(
            "This computer has no address {}. Use 0.0.0.0 for all of its addresses, in {file}.",
            address.ip()
        ),
        Some(ErrorKind::PermissionDenied) => format!(
            "The system refuses port {}. Use a port above 1024, in {file}.",
            address.port()
        ),
        _ => format!("Change address in {file}."),
    };
    format!("Could not start Rustbed on {address}: {error:#}. {advice}")
}
