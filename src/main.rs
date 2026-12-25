mod arena;
mod config;
mod game;
mod map;
mod maps;
mod net;

use std::env;
use std::net::SocketAddr;
use std::process::ExitCode;

use valence::prelude::*;

fn main() -> ExitCode {
    let bind = env::var("RUSTBED_ADDR").unwrap_or_else(|_| "127.0.0.1:25565".into());
    let Ok(address) = bind.parse::<SocketAddr>() else {
        eprintln!("RUSTBED_ADDR must be an IP address and port, such as 127.0.0.1:25565");
        return ExitCode::FAILURE;
    };

    let development = match env::var("RUSTBED_DEV").as_deref() {
        Ok("1") if address.ip().is_loopback() => true,
        Ok("0") | Err(env::VarError::NotPresent) => false,
        _ => {
            eprintln!("RUSTBED_DEV must be 0 or 1 and may only be enabled on loopback");
            return ExitCode::FAILURE;
        }
    };
    let network = match net::Network::bind(address, development) {
        Ok(network) => network,
        Err(error) => {
            eprintln!("Could not start Rustbed on {address}: {error:#}");
            return ExitCode::FAILURE;
        }
    };

    println!("Rustbed | Minecraft Java {} | {address}", net::releases());
    App::new()
        .add_plugins(
            DefaultPlugins
                .build()
                .disable::<valence::network::NetworkPlugin>(),
        )
        .add_plugins(network)
        .add_plugins(game::GamePlugin { development })
        // Reads `maps::MapsDir`, ./maps unless inserted before.
        .add_plugins(maps::HostedMaps)
        .run();
    ExitCode::SUCCESS
}
