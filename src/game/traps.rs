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
            let shop = game.shop.clone();
            let Some(trap) = shop.traps.get(trap) else {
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
            if trap.for_team {
                let allies = players.iter().filter(|(_, player, position, _)| {
                    player
                        .alive()
                        .is_some_and(|seat| seat.id == id && seat.team == team)
                        && near(position, ALLY_RANGE)
                });
                targets = allies.map(|(entity, ..)| entity).collect();
            }
            if trap.reveals {
                reveal(effects.get_mut(intruder).ok());
            }
            for player in targets {
                for &(effect, level, ticks) in &trap.effects {
                    apply.send(ApplyEffect {
                        player,
                        effect,
                        level,
                        ticks,
                    });
                }
            }
            triggered.send(TrapTriggered {
                id,
                team,
                trap: trap.name.clone(),
                intruder,
            });
        }
    }
}

/// Ends the invisibility of an intruder.
fn reveal(effects: Option<Mut<Effects>>) {
    if let Some(mut effects) = effects {
        effects.remove(StatusEffect::Invisibility);
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, spring.in_set(GameSet::Simulate));
}

#[cfg(test)]
mod tests;
