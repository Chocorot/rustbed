//! The big words in the middle of the screen, and the short ones above the
//! hotbar, for what happens in a match.

use valence::prelude::*;
use valence::protocol::packets::play::{SubtitleS2c, TitleFadeS2c, TitleS2c};
use valence::protocol::WritePacket;

use super::combat::Cause;
use super::format;
use super::items;
use super::matches::Match;
use super::player::{Life, Player};
use super::signals::*;
use super::ui::{Priority, ShowActionBar};
use crate::config::TimelineStep;

/// Ask for a title. Anyone may send it.
#[derive(Event, Clone, Debug)]
pub struct ShowTitle {
    pub player: Entity,
    pub title: String,
    pub subtitle: String,
    /// How long it stays, in ticks.
    pub stay: i32,
}

impl ShowTitle {
    pub fn new(player: Entity, title: impl Into<String>, subtitle: impl Into<String>) -> Self {
        Self {
            player,
            title: title.into(),
            subtitle: subtitle.into(),
            stay: 40,
        }
    }

    fn lasting(mut self, stay: i32) -> Self {
        self.stay = stay;
        self
    }
}

fn send(mut wanted: EventReader<ShowTitle>, mut clients: Query<&mut Client, Without<Despawned>>) {
    for event in wanted.read() {
        let Ok(mut client) = clients.get_mut(event.player) else {
            continue;
        };
        client.write_packet(&TitleFadeS2c {
            fade_in: 0,
            stay: event.stay,
            fade_out: 10,
        });
        // The subtitle first: the title is what brings both up.
        client.write_packet(&SubtitleS2c {
            subtitle_text: event.subtitle.clone().into_cow_text(),
        });
        client.write_packet(&TitleS2c {
            title_text: event.title.clone().into_cow_text(),
        });
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Everyone<'w, 's> {
    matches: Query<'w, 's, &'static Match>,
    players: Query<'w, 's, &'static Player>,
}

impl Everyone<'_, '_> {
    fn of(&self, id: Entity) -> Vec<(Entity, Option<usize>)> {
        let Ok(game) = self.matches.get(id) else {
            return Vec::new();
        };
        game.roster
            .iter()
            .map(|&entity| {
                (
                    entity,
                    self.players.get(entity).ok().and_then(|player| player.team),
                )
            })
            .collect()
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Phases<'w, 's> {
    countdown: EventReader<'w, 's, CountdownTick>,
    started: EventReader<'w, 's, MatchStarted>,
    ended: EventReader<'w, 's, MatchEnded>,
    reached: EventReader<'w, 's, TimelineReached>,
}

fn match_titles(mut events: Phases, everyone: Everyone, mut titles: EventWriter<ShowTitle>) {
    for event in events.countdown.read() {
        let color = if event.seconds > 3 { 'e' } else { 'c' };
        for (player, _) in everyone.of(event.id) {
            let number = format!("§{color}§l{}", event.seconds);
            titles.send(ShowTitle::new(player, number, "").lasting(15));
        }
    }
    for event in events.started.read() {
        for (player, team) in everyone.of(event.id) {
            let Ok(game) = everyone.matches.get(event.id) else {
                continue;
            };
            let own = team.map_or_else(String::new, |team| {
                format!(
                    "§7You are on the {} §7team",
                    format::team(game.base(team).color)
                )
            });
            titles.send(ShowTitle::new(player, "§e§lBED WARS", own));
        }
    }
    for event in events.ended.read() {
        for &(player, team) in &event.players {
            let (title, subtitle) = match event.winner {
                Some(winner) if winner == team => ("§6§lVICTORY!", "§7Your team won"),
                Some(_) => ("§c§lGAME OVER!", "§7Your team was defeated"),
                None => ("§e§lDRAW!", "§7Nobody won"),
            };
            titles.send(ShowTitle::new(player, title, subtitle).lasting(80));
        }
    }
    for event in events.reached.read() {
        let (title, subtitle) = match event.step {
            TimelineStep::BedsGone => ("§c§lBEDS DESTROYED!", "§7Nobody respawns any more"),
            TimelineStep::SuddenDeath => ("§c§lSUDDEN DEATH!", "§7The dragons are here"),
            _ => continue,
        };
        for (player, _) in everyone.of(event.id) {
            titles.send(ShowTitle::new(player, title, subtitle).lasting(60));
        }
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Fights<'w, 's> {
    died: EventReader<'w, 's, PlayerDied>,
    respawned: EventReader<'w, 's, PlayerRespawned>,
    beds: EventReader<'w, 's, BedBroken>,
    out: EventReader<'w, 's, TeamEliminated>,
    traps: EventReader<'w, 's, TrapTriggered>,
}

fn fight_titles(mut events: Fights, everyone: Everyone, mut titles: EventWriter<ShowTitle>) {
    for event in events.died.read() {
        if event.final_kill {
            // Not to someone who died by leaving for the lobby.
            if everyone
                .of(event.id)
                .iter()
                .any(|(p, _)| *p == event.victim)
            {
                let title =
                    ShowTitle::new(event.victim, "§c§lYOU DIED!", "§7You are now spectating");
                titles.send(title.lasting(60));
            }
            if let Some(killer) = event.killer.filter(|k| *k != event.victim) {
                titles.send(ShowTitle::new(killer, " ", "§b§lFINAL KILL!"));
            }
        }
    }
    for event in events.respawned.read() {
        titles.send(ShowTitle::new(event.player, "§a§lRESPAWNED!", "").lasting(20));
    }
    for event in events.beds.read() {
        for (player, team) in everyone.of(event.id) {
            if team == Some(event.team) {
                let title = ShowTitle::new(
                    player,
                    "§c§lBED DESTROYED!",
                    "§fYou will no longer respawn!",
                );
                titles.send(title.lasting(60));
            }
        }
    }
    for event in events.out.read() {
        for (player, team) in everyone.of(event.id) {
            if team == Some(event.team) {
                let title = ShowTitle::new(player, "§c§lTEAM ELIMINATED!", "");
                titles.send(title);
            }
        }
    }
    for event in events.traps.read() {
        for (player, team) in everyone.of(event.id) {
            if team == Some(event.team) {
                let subtitle = format!("§fSet off: {}", event.trap);
                titles.send(ShowTitle::new(player, "§c§lTRAP TRIGGERED!", subtitle));
            }
        }
    }
}

/// The seconds of a respawn that have been shown.
#[derive(Component)]
struct Counted(i64);

fn respawn_countdown(
    mut commands: Commands,
    server: Res<Server>,
    mut players: Query<(Entity, &Player, Option<&Counted>), Without<Despawned>>,
    mut titles: EventWriter<ShowTitle>,
) {
    let tick = server.current_tick();
    for (entity, player, counted) in &mut players {
        match player.life {
            Life::Respawning(timer) if !timer.done(tick) => {
                let left = timer.seconds_left(tick);
                if counted.is_none_or(|c| c.0 != left) {
                    commands.entity(entity).insert(Counted(left));
                    let subtitle = format!("§eYou will respawn in §c{left} §eseconds!");
                    let title = ShowTitle::new(entity, "§c§lYOU DIED!", subtitle);
                    titles.send(title.lasting(30));
                }
            }
            _ if counted.is_some() => {
                commands.entity(entity).remove::<Counted>();
            }
            _ => {}
        }
    }
}

fn currency_name(item: ItemKind) -> Option<&'static str> {
    Some(match item {
        ItemKind::IronIngot => "§fIron",
        ItemKind::GoldIngot => "§6Gold",
        ItemKind::Diamond => "§bDiamond",
        ItemKind::Emerald => "§2Emerald",
        _ => return None,
    })
}

#[derive(bevy_ecs::system::SystemParam)]
struct Doings<'w, 's> {
    picked: EventReader<'w, 's, ItemPickedUp>,
    placed: EventReader<'w, 's, BlockPlaced>,
    hurt: EventReader<'w, 's, PlayerHurt>,
}

fn bars(
    mut events: Doings,
    players: Query<(&Player, &Inventory, &Username)>,
    mut bars: EventWriter<ShowActionBar>,
) {
    let mut say = |player, priority, text| {
        bars.send(ShowActionBar {
            player,
            priority,
            text,
            ticks: 30,
        });
    };
    for event in events.picked.read() {
        if let Some(name) = currency_name(event.item) {
            let text = format!("§a+{} {name}", event.count);
            say(event.player, Priority::Pickup, text);
        }
    }
    for event in events.placed.read() {
        let Ok((_, inventory, _)) = players.get(event.player) else {
            continue;
        };
        // The stack that the block came from has one less already.
        let left: u32 = items::storage()
            .chain([items::OFF_HAND])
            .map(|slot| inventory.slot(slot))
            .filter(|stack| items::placed_block(stack.item) == Some(event.block))
            .map(|stack| u32::from(stack.count.max(0) as u8))
            .sum();
        say(
            event.player,
            Priority::Blocks,
            format!("§fBlocks: §a{left}"),
        );
    }
    for event in events.hurt.read() {
        let shot = event.cause == Cause::Projectile && !event.lethal;
        let Some(attacker) = event.attacker.filter(|a| shot && *a != event.victim) else {
            continue;
        };
        if let Ok((victim, _, name)) = players.get(event.victim) {
            let text = format!("§7{} is on §c{:.1} HP", name.0, victim.health);
            say(attacker, Priority::Target, text);
        }
    }
}

type Tracked<'a> = (
    Entity,
    &'a Player,
    &'a Position,
    &'a Username,
    &'a Inventory,
    &'a valence::inventory::HeldItem,
);

/// While a compass is in the hand, how far the nearest enemy is.
fn tracker(
    server: Res<Server>,
    players: Query<Tracked, Without<Despawned>>,
    mut bars: EventWriter<ShowActionBar>,
) {
    if server.current_tick() % 10 != 0 {
        return;
    }
    for (entity, player, position, _, inventory, held) in &players {
        let Some(seat) = player.alive() else {
            continue;
        };
        if inventory.slot(held.slot()).item != ItemKind::Compass {
            continue;
        }
        let nearest = players
            .iter()
            .filter(|(_, other, ..)| {
                other
                    .alive()
                    .is_some_and(|o| o.id == seat.id && o.team != seat.team)
            })
            .map(|(_, _, at, name, ..)| (at.0.distance(position.0), name))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((distance, name)) = nearest {
            bars.send(ShowActionBar {
                player: entity,
                priority: Priority::Tracker,
                text: format!("§fTracking: §a{} §f- {distance:.0}m", name.0),
                ticks: 15,
            });
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<ShowTitle>()
        .add_systems(
            Update,
            (match_titles, fight_titles, respawn_countdown, bars, tracker)
                .in_set(super::LookSet::Build),
        )
        .add_systems(Update, send.in_set(super::LookSet::Show));
}

#[cfg(test)]
mod tests;
