//! A clean stop, which is also how a restart begins: nobody else comes in, modules save, everyone is told why they
//! are sent away, and the server waits until the messages are out.

use std::time::{Duration, Instant};

use valence::client::DisconnectClient;
use valence::prelude::*;

use super::gate::{self, Closing, Gate};
use crate::game::signals::Stopping;

/// The longest wait for connections to close.
const DRAIN: Duration = Duration::from_secs(3);

/// Ask for the server to stop, and perhaps to start again. A stop that is asked
/// for during a restart ends the server.
#[derive(Event, Clone, Copy, Debug)]
pub struct StopRequest(pub Closing);

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shutdown {
    #[default]
    Running,
    /// `Stopping` was just sent. Players are still here.
    Saving,
    Draining(Instant),
}

impl Shutdown {
    /// Whether what happens now is only because the server stops.
    pub fn stopping(self) -> bool {
        self != Self::Running
    }
}

pub(super) fn advance(
    mut commands: Commands,
    mut shutdown: ResMut<Shutdown>,
    mut requests: EventReader<StopRequest>,
    gate: Res<Gate>,
    clients: Query<Entity, (With<Client>, Without<Despawned>)>,
    mut stopping: EventWriter<Stopping>,
    mut exit: EventWriter<AppExit>,
) {
    let mut asked = false;
    for request in requests.read() {
        gate.close(request.0);
        asked = true;
    }
    let farewell = gate.farewell().unwrap_or(gate::STOPPING);
    match *shutdown {
        Shutdown::Running if asked => {
            tracing::info!("{farewell}");
            stopping.send(Stopping);
            *shutdown = Shutdown::Saving;
        }
        Shutdown::Running => {}
        Shutdown::Saving => {
            send_away(&mut commands, &clients, farewell);
            *shutdown = Shutdown::Draining(Instant::now() + DRAIN);
        }
        Shutdown::Draining(deadline) => {
            send_away(&mut commands, &clients, farewell);
            if (clients.is_empty() && gate.online() == 0) || Instant::now() >= deadline {
                exit.send(AppExit::Success);
            }
        }
    }
}

fn send_away(
    commands: &mut Commands,
    clients: &Query<Entity, (With<Client>, Without<Despawned>)>,
    farewell: &str,
) {
    for client in clients {
        commands.add(DisconnectClient {
            client,
            reason: farewell.to_owned().into_text(),
        });
    }
}
