//! Traps: queued at the upgrades keeper, set off by an enemy who comes into the
//! base.

use valence::prelude::*;
use valence::protocol::status_effects::StatusEffect;

use super::effects::{ApplyEffect, Effects};
use super::matches::Match;
use super::player::Player;
use super::signals::TrapTriggered;
use super::GameSet;
use crate::arena;

/// How near the bed an enemy sets off a trap, in blocks.
const RANGE: f64 = 12.0;
/// How near the bed teammates get the Counter-Offensive bonus.
const ALLY_RANGE: f64 = 20.0;
/// Ticks before a team's next trap can go off.
const COOLDOWN: i64 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trap {
    Trespass,
    CounterOffensive,
    Alarm,
    MinerFatigue,
}

impl Trap {
    /// The name for `/buy`.
    #[cfg(test)]
    pub fn id(self) -> &'static str {
        match self {
            Self::Trespass => "its_a_trap",
            Self::CounterOffensive => "counter_offensive",
            Self::Alarm => "alarm_trap",
            Self::MinerFatigue => "miner_fatigue",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Trespass => "It's a Trap!",
            Self::CounterOffensive => "Counter-Offensive Trap",
            Self::Alarm => "Alarm Trap",
            Self::MinerFatigue => "Miner Fatigue Trap",
        }
    }

    /// What it does to the intruder, or for the team: effects and levels, and
    /// how long they last in seconds.
    fn effects(self) -> (&'static [(StatusEffect, u8)], i64) {
        match self {
            Self::Trespass => (
                &[(StatusEffect::Blindness, 1), (StatusEffect::Slowness, 1)],
                8,
            ),
            Self::CounterOffensive => (
                &[(StatusEffect::Speed, 2), (StatusEffect::JumpBoost, 2)],
                15,
            ),
            Self::Alarm => (&[], 0),
            Self::MinerFatigue => (&[(StatusEffect::MiningFatigue, 1)], 10),
        }
    }
}

/// A player who drank magic milk sets off no traps until this tick.
#[derive(Component, Clone, Copy)]
pub struct TrapImmunity(pub i64);

/// When each team of a match can next be helped by a trap.
#[derive(Component, Default)]
struct Cooldowns(Vec<i64>);

#[allow(clippy::too_many_arguments)] // What a trap touches.
fn spring(
    mut commands: Commands,
    server: Res<Server>,
    mut matches: Query<(Entity, &mut Match, Option<&mut Cooldowns>), Without<Despawned>>,
    players: Query<(Entity, &Player, &Position, Option<&TrapImmunity>), Without<Despawned>>,
    mut effects: Query<&mut Effects>,
    mut apply: EventWriter<ApplyEffect>,
    mut triggered: EventWriter<TrapTriggered>,
) {
    let tick = server.current_tick();
    for (id, mut game, cooldowns) in &mut matches {
        let Some(mut cooldowns) = cooldowns else {
            commands.entity(id).insert(Cooldowns::default());
            continue;
        };
        if !game.playing() {
            continue;
        }
        cooldowns.0.resize(game.teams.len(), 0);
        for team in 0..game.teams.len() {
            let Some(trap) = game.teams[team].upgrades.traps[0] else {
                continue;
            };
            if tick < cooldowns.0[team] || game.teams[team].eliminated {
                continue;
            }
            let base = arena::center(game.base(team).bed.foot);
            let near = |position: &Position, range: f64| {
                position.0.distance_squared(base) <= range * range
            };
            let intruder = players.iter().find(|(_, player, position, immune)| {
                player
                    .alive()
                    .is_some_and(|seat| seat.id == id && seat.team != team)
                    && immune.is_none_or(|immune| tick >= immune.0)
                    && near(position, RANGE)
            });
            let Some((intruder, ..)) = intruder else {
                continue;
            };
            let queue = &mut game.teams[team].upgrades.traps;
            *queue = [queue[1], queue[2], None];
            cooldowns.0[team] = tick + COOLDOWN;
            let mut targets = vec![intruder];
            if trap == Trap::CounterOffensive {
                let allies = players.iter().filter(|(_, player, position, _)| {
                    player
                        .alive()
                        .is_some_and(|seat| seat.id == id && seat.team == team)
                        && near(position, ALLY_RANGE)
                });
                targets = allies.map(|(entity, ..)| entity).collect();
            }
            if trap == Trap::Alarm {
                reveal(effects.get_mut(intruder).ok(), tick);
            }
            let (given, seconds) = trap.effects();
            for player in targets {
                for &(effect, level) in given {
                    apply.send(ApplyEffect {
                        player,
                        effect,
                        level,
                        ticks: seconds * 20,
                    });
                }
            }
            triggered.send(TrapTriggered {
                id,
                team,
                trap: trap.name(),
                intruder,
            });
        }
    }
}

/// Ends the invisibility of an intruder.
fn reveal(effects: Option<Mut<Effects>>, tick: i64) {
    if let Some(mut effects) = effects {
        for active in &mut effects.0 {
            if active.effect == StatusEffect::Invisibility {
                active.until = tick;
            }
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, spring.in_set(GameSet::Simulate));
}

#[cfg(test)]
mod tests;
