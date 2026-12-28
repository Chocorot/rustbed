//! A player who leaves a match, by `/lobby` or by disconnecting, keeps their
//! place while their bed stands. `/rejoin`, or joining again, brings them back.

use valence::prelude::*;

use super::commands::{Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply};
use super::matches::{Away, Match, MatchId};
use super::player::{self, Life, Player, PlayerQuery};
use super::signals::{MatchStarted, PlayerDied, PlayerRejoined, SeatReserved};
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

/// Someone on the way out of a match, by `/lobby` or by disconnecting.
pub(super) struct Leaver<'a> {
    pub entity: Entity,
    pub name: &'a str,
    pub player: &'a Player,
    pub position: DVec3,
    pub inventory: &'a Inventory,
    pub cursor: &'a ItemStack,
    pub gear: items::Gear,
    /// Whether to keep a place for them.
    pub returns: bool,
}

#[derive(bevy_ecs::system::SystemParam)]
pub(super) struct Departures<'w, 's> {
    commands: Commands<'w, 's>,
    gameplay: Res<'w, Gameplay>,
    pub matches: Query<'w, 's, (Entity, &'static mut Match), Without<Despawned>>,
    reserved: EventWriter<'w, SeatReserved>,
    died: EventWriter<'w, PlayerDied>,
}

impl Departures<'_, '_> {
    /// Settles what leaving a running match costs, and keeps the place of the
    /// player while their bed stands. Returns the ticks they have to come back.
    pub fn leave(&mut self, leaver: &Leaver, tick: i64) -> Option<i64> {
        let seat = leaver.player.seat()?;
        let (_, mut game) = self.matches.get_mut(seat.id).ok()?;
        if !game.playing() || leaver.player.life == Life::Eliminated {
            return None;
        }
        let bed = game.teams[seat.team].bed;
        // Leaving does not save anyone from a fight.
        if leaver.player.life == Life::Alive {
            let window = self.gameplay.combat.kill_credit_ticks;
            let recent: Vec<_> = leaver
                .player
                .attackers
                .iter()
                .filter(|(_, at)| tick - at <= window)
                .map(|(attacker, _)| *attacker)
                .collect();
            let resources = player::carried(leaver.inventory, leaver.cursor);
            if let Some(&killer) = recent.last() {
                self.died.send(PlayerDied {
                    id: seat.id,
                    victim: leaver.entity,
                    killer: Some(killer),
                    cause: Cause::Melee,
                    final_kill: !bed,
                    assists: recent[..recent.len() - 1].to_vec(),
                    position: leaver.position,
                    resources,
                });
            } else {
                let until = tick + self.gameplay.rounds.pickup_delay_ticks;
                for (item, mut count) in resources {
                    while count > 0 {
                        let amount = count.min(item.max_stack() as u16);
                        count -= amount;
                        let stack = ItemStack::new(item, amount as i8, None);
                        let at = leaver.position;
                        drops::spawn(&mut self.commands, seat.id, at, stack, until);
                    }
                }
            }
        }
        let time = self.gameplay.rounds.rejoin_ticks;
        if !bed || time <= 0 || !leaver.returns {
            return None;
        }
        game.away.push(Away {
            name: leaver.name.to_owned(),
            team: seat.team,
            until: Timer::after(tick, time),
            old: leaver.entity,
            gear: leaver.gear,
        });
        self.reserved.send(SeatReserved {
            id: seat.id,
            player: leaver.entity,
            name: leaver.name.to_owned(),
        });
        Some(time)
    }
}

type Gone = (
    Entity,
    &'static Player,
    &'static Username,
    &'static Position,
    &'static Inventory,
    &'static CursorItem,
    Option<&'static items::Gear>,
);

/// Notes the place of those whose connection has just gone. This runs before
/// their match forgets them.
fn reserve(server: Res<Server>, gone: Query<Gone, Added<Despawned>>, mut departures: Departures) {
    for (entity, player, name, position, inventory, cursor, gear) in &gone {
        let leaver = Leaver {
            entity,
            name: &name.0,
            player,
            position: position.0,
            inventory,
            cursor: &cursor.0,
            gear: gear.copied().unwrap_or_default(),
            returns: true,
        };
        departures.leave(&leaver, server.current_tick());
    }
}

/// Playing another match gives up the place in the last one.
fn give_up(
    mut started: EventReader<MatchStarted>,
    mut matches: Query<(Entity, &mut Match), Without<Despawned>>,
    names: Query<&Username>,
) {
    for event in started.read() {
        let Ok((_, game)) = matches.get(event.id) else {
            continue;
        };
        let playing: Vec<_> = game.roster.iter().flat_map(|&p| names.get(p)).collect();
        for (_, mut other) in matches.iter_mut().filter(|(id, _)| *id != event.id) {
            other
                .away
                .retain(|away| !playing.iter().any(|name| name.0 == away.name));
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
        let name = names.get(entity);
        name.is_ok_and(|name| matches.iter().any(|game| game.keeps(&name.0)))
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
            replies.send(Reply::error(command.sender, "There is no match to rejoin."));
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
            // Someone still on their way to another world arrives there first.
            Returning::Ask(_)
                if matches!(
                    entry.player.life,
                    Life::Arriving(_) | Life::Joining(_) | Life::ComingToWatch(_)
                ) => {}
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
    app.add_command(
        CommandSpec::new("rejoin", Permission::Player, Args::Nothing).aliases(&[("rj", "")]),
    )
    .add_systems(
        Update,
        (give_up, reserve, arrivals, bring_back)
            .chain()
            .in_set(GameSet::Lifecycle)
            .before(player::LifeSystems),
    );
}

#[cfg(test)]
mod tests;
