mod arena;
mod game;

use std::env;
use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::atomic::Ordering;

use valence::network::{async_trait, HandshakeData, ServerListPing};
use valence::{MINECRAFT_VERSION, PROTOCOL_VERSION};

use valence::prelude::*;

fn main() -> ExitCode {
    let bind = env::var("SKYFORGE_ADDR").unwrap_or_else(|_| "127.0.0.1:25565".into());
    let Ok(address) = bind.parse::<SocketAddr>() else {
        eprintln!("SKYFORGE_ADDR must be an IP address and port, such as 127.0.0.1:25565");
        return ExitCode::FAILURE;
    };

    let development = match env::var("SKYFORGE_DEV").as_deref() {
        Ok("1") if address.ip().is_loopback() => true,
        Ok("0") | Err(env::VarError::NotPresent) => false,
        _ => {
            eprintln!("SKYFORGE_DEV must be 0 or 1 and may only be enabled on loopback");
            return ExitCode::FAILURE;
        }
    };
    let connection_mode = if address.ip().is_loopback() {
        ConnectionMode::Offline
    } else {
        ConnectionMode::Online {
            prevent_proxy_connections: false,
        }
    };
    println!("Skyforge | Minecraft Java 1.20.1 | {address}");
    App::new()
        .insert_resource(NetworkSettings {
            address,
            max_players: game::MAX_PLAYERS,
            connection_mode,
            callbacks: SkyforgeStatus.into(),
            ..Default::default()
        })
        .add_plugins(DefaultPlugins)
        .add_plugins(game::GamePlugin { development })
        .run();
    ExitCode::SUCCESS
}

struct SkyforgeStatus;

#[async_trait]
impl NetworkCallbacks for SkyforgeStatus {
    async fn server_list_ping(
        &self,
        shared: &SharedNetworkState,
        _remote: SocketAddr,
        _handshake: &HandshakeData,
    ) -> ServerListPing {
        ServerListPing::Respond {
            online_players: shared.player_count().load(Ordering::Relaxed) as i32,
            max_players: shared.max_players() as i32,
            player_sample: Vec::new(),
            description: "Skyforge | Island Bed Wars".into_text(),
            favicon_png: &[],
            version_name: MINECRAFT_VERSION.to_owned(),
            protocol: PROTOCOL_VERSION,
        }
    }
}
