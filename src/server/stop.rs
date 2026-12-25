//! A clean stop: nobody else comes in, modules save, everyone is told why they
//! are sent away, and the server waits until the messages are out.

use std::time::{Duration, Instant};

use valence::client::DisconnectClient;
use valence::prelude::*;

use super::gate::{self, Gate};
use crate::game::signals::Stopping;

/// The longest wait for connections to close.
const DRAIN: Duration = Duration::from_secs(3);

/// Ask for the server to stop.
#[derive(Event, Clone, Copy, Debug)]
pub struct StopRequest;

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
    #[allow(dead_code)] // For modules that count wins and losses.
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
    let asked = requests.read().count() > 0;
    match *shutdown {
        Shutdown::Running if asked => {
            tracing::info!("Stopping.");
            gate.close();
            stopping.send(Stopping);
            *shutdown = Shutdown::Saving;
        }
        Shutdown::Running => {}
        Shutdown::Saving => {
            send_away(&mut commands, &clients);
            *shutdown = Shutdown::Draining(Instant::now() + DRAIN);
        }
        Shutdown::Draining(deadline) => {
            send_away(&mut commands, &clients);
            if (clients.is_empty() && gate.online() == 0) || Instant::now() >= deadline {
                exit.send(AppExit::Success);
            }
        }
    }
}

fn send_away(commands: &mut Commands, clients: &Query<Entity, (With<Client>, Without<Despawned>)>) {
    for client in clients {
        commands.add(DisconnectClient {
            client,
            reason: gate::STOPPING.into_text(),
        });
    }
}
