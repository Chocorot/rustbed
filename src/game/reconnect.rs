//! A player who disconnects keeps their place while their bed stands. Their
//! body is gone; joining again, or `/rejoin`, brings them back.

use valence::prelude::*;

use super::commands::{CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply};
use super::matches::{Away, Match, MatchId};
use super::player::{self, Life, Player, PlayerQuery};
use super::signals::{PlayerDied, PlayerRejoined, SeatReserved};
use super::timer::Timer;
use super::{combat::Cause, drops, items, GameSet};
use crate::config::Gameplay;

/// Ticks a new connection waits, so that its client has the lobby before it
/// changes world again.
const SETTLE: i64 = 5;

/// A connection that may belong to a match, or one on its way back.
#[derive(Component, Clone, Copy)]
enum Returning {
    Ask(Timer),
    /// In the world of the match, and to be placed on the next tick.
    Placing(Timer),
}

#[derive(bevy_ecs::query::QueryData)]
struct Leaver {
    entity: Entity,
    player: &'static Player,
    name: &'static Username,
    position: &'static Position,
    inventory: &'static Inventory,
    cursor: &'static CursorItem,
    gear: Option<&'static items::Gear>,
}

/// Notes the place of those whose connection has just gone. This runs before
/// their match forgets them.
fn reserve(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut matches: Query<&mut Match, Without<Despawned>>,
    gone: Query<Leaver, Added<Despawned>>,
    mut reserved: EventWriter<SeatReserved>,
    mut died: EventWriter<PlayerDied>,
) {
    let tick = server.current_tick();
    for leaver in &gone {
        let Some(seat) = leaver.player.seat() else {
            continue;
        };
        let Ok(mut game) = matches.get_mut(seat.id) else {
            continue;
        };
        if !game.playing() || leaver.player.life == Life::Eliminated {
            continue;
        }
        let bed = game.teams[seat.team].bed;
        // Pulling the plug does not save anyone from a fight.
        if leaver.player.life == Life::Alive {
            let window = gameplay.combat.kill_credit_ticks;
            let recent: Vec<_> = leaver
                .player
                .attackers
                .iter()
                .filter(|(_, at)| tick - at <= window)
                .map(|(attacker, _)| *attacker)
                .collect();
            let resources = player::carried(leaver.inventory, &leaver.cursor.0);
            if let Some(&killer) = recent.last() {
                died.send(PlayerDied {
                    id: seat.id,
                    victim: leaver.entity,
                    killer: Some(killer),
                    cause: Cause::Melee,
                    final_kill: !bed,
                    assists: recent[..recent.len() - 1].to_vec(),
                    position: leaver.position.0,
                    resources,
                });
            } else {
                let until = tick + gameplay.rounds.pickup_delay_ticks;
                let at = leaver.position.0;
                for (item, mut count) in resources {
                    while count > 0 {
                        let amount = count.min(item.max_stack() as u16);
                        count -= amount;
                        let stack = ItemStack::new(item, amount as i8, None);
                        drops::spawn(&mut commands, seat.id, at, stack, Some(until));
                    }
                }
            }
        }
        if bed && gameplay.rounds.rejoin_ticks > 0 {
            game.away.push(Away {
                name: leaver.name.0.clone(),
                team: seat.team,
                until: Timer::after(tick, gameplay.rounds.rejoin_ticks),
                old: leaver.entity,
                gear: leaver.gear.copied().unwrap_or_default(),
            });
            reserved.send(SeatReserved {
                id: seat.id,
                player: leaver.entity,
                name: leaver.name.0.clone(),
            });
        }
    }
}

fn arrivals(
    mut commands: Commands,
    server: Res<Server>,
    clients: Query<Entity, Added<Client>>,
    mut invoked: EventReader<CommandInvoked>,
    matches: Query<&Match, Without<Despawned>>,
    names: Query<&Username>,
    mut replies: EventWriter<Reply>,
) {
    let tick = server.current_tick();
    let held = |entity| {
        names.get(entity).is_ok_and(|name| {
            matches
                .iter()
                .any(|game| game.away.iter().any(|away| away.name == name.0))
        })
    };
    // Only those with a seat are marked, so that the others stay as they are.
    for entity in clients.iter().filter(|&entity| held(entity)) {
        commands
            .entity(entity)
            .insert(Returning::Ask(Timer::after(tick, SETTLE)));
    }
    for command in invoked.read().filter(|c| c.name == "rejoin") {
        let Some(entity) = command.sender.player() else {
            continue;
        };
        if held(entity) {
            commands
                .entity(entity)
                .insert(Returning::Ask(Timer::after(tick, 0)));
        } else {
            replies.send(Reply::to_player(entity, "There is no match to rejoin."));
        }
    }
}

/// Puts a returning player into their match. They respawn like the dead do.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn bring_back(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut matches: Query<(Entity, &mut Match), Without<Despawned>>,
    mut players: Query<(PlayerQuery, &Username, &Returning), Without<Despawned>>,
    mut rejoined: EventWriter<PlayerRejoined>,
) {
    let tick = server.current_tick();
    for (mut entry, name, returning) in &mut players {
        let entity = entry.entity;
        match *returning {
            Returning::Ask(timer) if timer.done(tick) => {
                commands.entity(entity).remove::<Returning>();
                if entry.player.team.is_some() {
                    continue;
                }
                let Some((id, away)) = take_seat(&mut matches, &name.0) else {
                    continue;
                };
                let Ok((_, mut game)) = matches.get_mut(id) else {
                    continue;
                };
                game.roster.push(entity);
                entry.player.match_id = Some(id);
                entry.player.team = Some(away.team);
                let back = Timer::after(tick, gameplay.rounds.respawn_ticks);
                entry.player.life = Life::Respawning(back);
                player::set_layer(&mut entry, id);
                let placing = Returning::Placing(Timer::after(tick, 1));
                commands
                    .entity(entity)
                    .insert((placing, away.gear.after_absence()));
                rejoined.send(PlayerRejoined {
                    id,
                    player: entity,
                    old: away.old,
                });
            }
            Returning::Placing(timer) if timer.done(tick) => {
                commands.entity(entity).remove::<Returning>();
                let Some(seat) = entry.player.seat() else {
                    continue;
                };
                if let Ok((_, game)) = matches.get(seat.id) {
                    items::clear(&mut entry);
                    *entry.mode = GameMode::Spectator;
                    player::watch_from_above(&mut entry, game);
                    player::send_health(&mut entry.client, gameplay.combat.health);
                }
            }
            _ => {}
        }
    }
}

fn take_seat(
    matches: &mut Query<(Entity, &mut Match), Without<Despawned>>,
    name: &str,
) -> Option<(MatchId, Away)> {
    for (id, mut game) in matches {
        if let Some(index) = game.away.iter().position(|away| away.name == name) {
            return Some((id, game.away.swap_remove(index)));
        }
    }
    None
}

pub(super) fn plugin(app: &mut App) {
    app.add_command(CommandSpec::simple(
        "rejoin",
        "/rejoin",
        Permission::Everyone,
    ))
    .add_systems(
        Update,
        (reserve, arrivals, bring_back)
            .chain()
            .in_set(GameSet::Lifecycle)
            .before(player::LifeSystems),
    );
}

#[cfg(test)]
mod tests;
