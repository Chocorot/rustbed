//! How players move and whether they do anything: where they were in the last
//! ticks, which gives their speed and lets a hit allow for ping, and who is
//! away from the keys.

use valence::event_loop::PacketEvent;
use valence::prelude::*;
use valence::protocol::packets::play::{
    HandSwingC2s, PlayerActionC2s, PlayerInteractBlockC2s, PlayerInteractEntityC2s,
    PlayerInteractItemC2s,
};

use super::player::Player;
use super::signals::AfkChanged;
use super::GameSet;
use crate::config::Gameplay;

/// The positions kept, one a tick. `combat.rewind_ticks` may not ask for more.
const KEPT: usize = 24;
/// No player moves farther in a tick on their own; more is a teleport.
const FASTEST: f64 = 1.5;

#[derive(Component)]
pub struct Trail {
    /// The newest at `head`.
    positions: [DVec3; KEPT],
    head: usize,
    len: usize,
    look: (f32, f32),
    /// The last tick in which the player moved, looked or acted.
    active: i64,
    pub afk: bool,
}

impl Trail {
    pub fn new(position: DVec3, tick: i64) -> Self {
        Self {
            positions: [position; KEPT],
            head: 0,
            len: 1,
            look: (0.0, 0.0),
            active: tick,
            afk: false,
        }
    }

    /// Takes in where the player is now, once in each tick.
    pub fn push(&mut self, position: DVec3) {
        // A jump this long is a teleport, and the past says nothing any more.
        if position.distance_squared(self.back(0)) > 16.0 {
            self.restart(position);
            return;
        }
        self.head = (self.head + 1) % KEPT;
        self.positions[self.head] = position;
        self.len = (self.len + 1).min(KEPT);
    }

    /// Forgets the past, after a teleport.
    fn restart(&mut self, position: DVec3) {
        self.positions = [position; KEPT];
        self.len = 1;
    }

    /// The position some ticks ago, or the oldest that is known.
    pub fn back(&self, ticks: usize) -> DVec3 {
        let ticks = ticks.min(self.len.saturating_sub(1));
        self.positions[(self.head + KEPT - ticks) % KEPT]
    }

    /// The speed in blocks per tick, from the last two ticks, so that one tick
    /// without a packet does not count as standing.
    pub fn velocity(&self) -> DVec3 {
        let step = self.back(0) - self.back(1);
        let step = if step == DVec3::ZERO {
            (self.back(1) - self.back(2)) * 0.5
        } else {
            step
        };
        if step.is_finite() && step.length_squared() <= FASTEST * FASTEST {
            step
        } else {
            DVec3::ZERO
        }
    }
}

fn add(
    mut commands: Commands,
    server: Res<Server>,
    players: Query<(Entity, &Position), Added<Player>>,
) {
    for (entity, position) in &players {
        let trail = Trail::new(position.0, server.current_tick());
        commands.entity(entity).insert(trail);
    }
}

fn record(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut packets: EventReader<PacketEvent>,
    mut players: Query<(Entity, &Position, &Look, &mut Trail), Without<Despawned>>,
    mut changed: EventWriter<AfkChanged>,
) {
    let tick = server.current_tick();
    for event in packets.read() {
        let acted = event.decode::<HandSwingC2s>().is_some()
            || event.decode::<PlayerActionC2s>().is_some()
            || event.decode::<PlayerInteractBlockC2s>().is_some()
            || event.decode::<PlayerInteractItemC2s>().is_some()
            || event.decode::<PlayerInteractEntityC2s>().is_some();
        if acted {
            if let Ok((.., mut trail)) = players.get_mut(event.client) {
                trail.active = tick;
            }
        }
    }
    let limit = gameplay.combat.afk_ticks;
    for (entity, position, look, mut trail) in &mut players {
        // A push moves an idle player, so only the look counts besides what
        // they do and the steps that they take.
        let moved = position.0 != trail.back(0);
        let looked = (look.yaw, look.pitch) != trail.look;
        trail.push(position.0);
        if moved || looked {
            trail.look = (look.yaw, look.pitch);
            trail.active = tick;
        }
        let afk = limit > 0 && tick - trail.active >= limit;
        if afk != trail.afk {
            trail.afk = afk;
            changed.send(AfkChanged {
                player: entity,
                afk,
            });
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (add, record).chain().in_set(GameSet::Input));
}
