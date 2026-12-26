//! The big words in the middle of the screen, and the short ones above the
//! hotbar, for what happens in a match.

use std::collections::HashMap;

use valence::prelude::*;
use valence::protocol::packets::play::{SubtitleS2c, TitleFadeS2c, TitleS2c};
use valence::protocol::WritePacket;

use super::combat::Cause;
use super::format;
use super::matches::Match;
use super::player::{Life, Player};
use super::signals::*;
use super::ui::{Priority, ShowActionBar};
use crate::config::{Say, Texts, TimelineStep, Values};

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
    pub fn new(player: Entity, (title, subtitle): (String, String)) -> Self {
        Self {
            player,
            title,
            subtitle,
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
        if event.title.is_empty() && event.subtitle.is_empty() {
            continue; // The host does not want this one.
        }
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

fn match_titles(
    texts: Res<Texts>,
    mut events: Phases,
    everyone: Everyone,
    mut titles: EventWriter<ShowTitle>,
) {
    for event in events.countdown.read() {
        let say = if event.seconds > 3 {
            Say::TitleCountdown
        } else {
            Say::TitleCountdownEnd
        };
        let words = texts.pair(say, &[("seconds", &event.seconds)]);
        for (player, _) in everyone.of(event.id) {
            titles.send(ShowTitle::new(player, words.clone()).lasting(15));
        }
    }
    for event in events.started.read() {
        for (player, team) in everyone.of(event.id) {
            let Ok(game) = everyone.matches.get(event.id) else {
                continue;
            };
            let own = team.map(|team| format::team(game.base(team).color));
            let shown = own.clone().unwrap_or_default();
            let mut words = texts.pair(Say::TitleStart, &[("team", &shown)]);
            if own.is_none() {
                words.1.clear();
            }
            titles.send(ShowTitle::new(player, words));
        }
    }
    for event in events.ended.read() {
        for &(player, team) in &event.players {
            let say = match event.winner {
                Some(winner) if winner == team => Say::TitleVictory,
                Some(_) => Say::TitleDefeat,
                None => Say::TitleDraw,
            };
            titles.send(ShowTitle::new(player, texts.pair(say, &[])).lasting(80));
        }
    }
    for event in events.reached.read() {
        let say = match event.step {
            TimelineStep::BedsGone => Say::TitleBedsGone,
            TimelineStep::SuddenDeath => Say::TitleSuddenDeath,
            _ => continue,
        };
        for (player, _) in everyone.of(event.id) {
            titles.send(ShowTitle::new(player, texts.pair(say, &[])).lasting(60));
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

fn fight_titles(
    texts: Res<Texts>,
    mut events: Fights,
    everyone: Everyone,
    mut titles: EventWriter<ShowTitle>,
) {
    let plain = |player, say| ShowTitle::new(player, texts.pair(say, &[]));
    for event in events.died.read() {
        if event.final_kill {
            // Not to someone who died by leaving for the lobby.
            if everyone
                .of(event.id)
                .iter()
                .any(|(p, _)| *p == event.victim)
            {
                titles.send(plain(event.victim, Say::TitleDiedForGood).lasting(60));
            }
            if let Some(killer) = event.killer.filter(|k| *k != event.victim) {
                titles.send(plain(killer, Say::TitleFinalKill));
            }
        }
    }
    for event in events.respawned.read() {
        titles.send(plain(event.player, Say::TitleRespawned).lasting(20));
    }
    for event in events.beds.read() {
        for (player, team) in everyone.of(event.id) {
            if team == Some(event.team) {
                titles.send(plain(player, Say::TitleBedDestroyed).lasting(60));
            }
        }
    }
    for event in events.out.read() {
        for (player, team) in everyone.of(event.id) {
            if team == Some(event.team) {
                titles.send(plain(player, Say::TitleTeamEliminated));
            }
        }
    }
    for event in events.traps.read() {
        for (player, team) in everyone.of(event.id) {
            if team == Some(event.team) {
                let words = texts.pair(Say::TitleTrap, &[("trap", &event.trap)]);
                titles.send(ShowTitle::new(player, words));
            }
        }
    }
}

/// The seconds of a respawn that have been shown.
#[derive(Component)]
struct Counted(i64);

fn respawn_countdown(
    mut commands: Commands,
    texts: Res<Texts>,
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
                    let words = texts.pair(Say::TitleDied, &[("seconds", &left)]);
                    titles.send(ShowTitle::new(entity, words).lasting(30));
                }
            }
            _ if counted.is_some() => {
                commands.entity(entity).remove::<Counted>();
            }
            _ => {}
        }
    }
}

/// The resources, as the line above the hotbar names them.
const RESOURCES: [(ItemKind, &str, &str); 4] = [
    (ItemKind::IronIngot, "§f", "Iron"),
    (ItemKind::GoldIngot, "§6", "Gold"),
    (ItemKind::Diamond, "§b", "Diamond"),
    (ItemKind::Emerald, "§2", "Emerald"),
];
/// How long the line stays, and pickups within that time count together.
const GATHERED_TICKS: i64 = 30;

/// What a player picked up lately, by `RESOURCES`.
#[derive(Component, Default)]
struct Gathered {
    counts: [u32; 4],
    until: i64,
}

impl Gathered {
    fn line(&self) -> String {
        let kinds = RESOURCES.iter().zip(self.counts);
        let parts = kinds.filter(|(_, count)| *count > 0);
        let parts: Vec<_> = parts
            .map(|((_, color, name), count)| format!("{color}+{count} {name}"))
            .collect();
        parts.join("  ")
    }
}

/// Says what was picked up, all together.
fn pickups(
    mut commands: Commands,
    server: Res<Server>,
    mut picked: EventReader<ItemPickedUp>,
    mut players: Query<&mut Gathered>,
    mut bars: EventWriter<ShowActionBar>,
) {
    let tick = server.current_tick();
    let mut now: HashMap<Entity, [u32; 4]> = HashMap::new();
    for event in picked.read() {
        if let Some(kind) = RESOURCES.iter().position(|(item, ..)| *item == event.item) {
            now.entry(event.player).or_default()[kind] += event.count.max(0) as u32;
        }
    }
    for (player, more) in now {
        let mut fresh = Gathered::default();
        let known = players.get_mut(player);
        let is_new = known.is_err();
        let mut known = known.ok();
        let gathered = known.as_deref_mut().unwrap_or(&mut fresh);
        if tick >= gathered.until {
            gathered.counts = [0; 4];
        }
        gathered.until = tick + GATHERED_TICKS;
        for (count, more) in gathered.counts.iter_mut().zip(more) {
            *count += more;
        }
        bars.send(ShowActionBar {
            player,
            priority: Priority::Pickup,
            text: gathered.line(),
            ticks: GATHERED_TICKS,
        });
        if is_new {
            commands.entity(player).insert(fresh);
        }
    }
}

/// Tells an archer how much health the target has left.
fn hits(
    texts: Res<Texts>,
    mut hurt: EventReader<PlayerHurt>,
    players: Query<(&Player, &Username)>,
    mut bars: EventWriter<ShowActionBar>,
) {
    for event in hurt.read() {
        let shot = event.cause == Cause::Projectile && !event.lethal;
        let Some(attacker) = event.attacker.filter(|a| shot && *a != event.victim) else {
            continue;
        };
        if let Ok((victim, name)) = players.get(event.victim) {
            let health = format!("{:.1}", victim.health);
            let values: Values = &[("player", &name.0), ("health", &health)];
            let text = texts.say(Say::HotbarTarget, values);
            bars.send(ShowActionBar {
                player: attacker,
                priority: Priority::Target,
                text,
                ticks: 30,
            });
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
    texts: Res<Texts>,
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
            let distance = format!("{distance:.0}");
            let values: Values = &[("player", &name.0), ("distance", &distance)];
            bars.send(ShowActionBar {
                player: entity,
                priority: Priority::Tracker,
                text: texts.say(Say::HotbarTracking, values),
                ticks: 15,
            });
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<ShowTitle>()
        .add_systems(
            Update,
            (
                match_titles,
                fight_titles,
                respawn_countdown,
                pickups,
                hits,
                tracker,
            )
                .in_set(super::LookSet::Build),
        )
        .add_systems(Update, send.in_set(super::LookSet::Show));
}

#[cfg(test)]
mod tests;
