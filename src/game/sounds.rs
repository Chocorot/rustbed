//! Sounds and particles that a client does not make by itself. Clients play
//! their own footsteps, the blocks they place and break, and their own pain.
//!
//! Which they are is in `sounds.toml` and `effects.toml`, see `config::Sounds` and
//! `config::Visuals`.

use std::borrow::Cow;

use valence::entity::EntityId;
use valence::inventory::{ClickSlotEvent, OpenInventory};
use valence::prelude::*;
use valence::protocol::packets::play::particle_s2c::{Particle, ParticleS2c};
use valence::protocol::packets::play::{ItemPickupAnimationS2c, WorldEventS2c};
use valence::protocol::sound::{Sound, SoundCategory};
use valence::protocol::{VarInt, WritePacket};

use super::combat::Cause;
use super::matches::{Match, Phase};
use super::operator::strike;
use super::player::{Life, Player};
use super::shop::BuyRequest;
use super::signals::*;
use super::stats::LevelUp;
use crate::arena;
use crate::config::{Cue, Moment, Sounds, TimelineStep, Tone, Visual, Visuals};

const BLOCK_BROKEN: i32 = 2001;
/// Half-hearts at which the heart is heard.
const LOW_HEALTH: f32 = 6.0;

/// Plays a sound for one player only.
fn tell(client: &mut Client, position: DVec3, tone: Tone) {
    if let Some((sound, pitch)) = tone {
        client.play_sound(sound, SoundCategory::Player, position, 1.0, pitch);
    }
}

/// A cloud of particles, for one player.
fn burst(client: &mut Client, particle: Particle, at: DVec3, spread: f32, count: i32) {
    client.write_packet(&ParticleS2c {
        particle: Cow::Owned(particle),
        long_distance: true,
        position: at,
        offset: Vec3::splat(spread),
        max_speed: 0.1,
        count,
    });
}

#[derive(bevy_ecs::system::SystemParam)]
struct Listeners<'w, 's> {
    commands: Commands<'w, 's>,
    server: Res<'w, Server>,
    visuals: Res<'w, Visuals>,
    sounds: Res<'w, Sounds>,
    matches: Query<'w, 's, &'static Match>,
    clients: Query<
        'w,
        's,
        (&'static mut Client, &'static Position, &'static EntityId),
        Without<Despawned>,
    >,
}

impl Listeners<'_, '_> {
    fn one(&mut self, player: Entity, cue: Cue) {
        let tone = self.sounds.get(cue);
        if let Ok((mut client, position, _)) = self.clients.get_mut(player) {
            tell(&mut client, position.0, tone);
        }
    }

    /// Runs for every player in the match.
    fn each(&mut self, id: Entity, mut hear: impl FnMut(Entity, &mut Client, DVec3, EntityId)) {
        let Ok(game) = self.matches.get(id) else {
            return;
        };
        for player in game.audience() {
            if let Ok((mut client, position, entity_id)) = self.clients.get_mut(player) {
                hear(player, &mut client, position.0, *entity_id);
            }
        }
    }

    fn all(&mut self, id: Entity, cue: Cue) {
        let tone = self.sounds.get(cue);
        self.each(id, |_, client, position, _| tell(client, position, tone));
    }

    /// Shows the effects of a moment to everyone in a match.
    fn show(&mut self, id: Entity, moment: Moment, at: DVec3) {
        for visual in self.visuals.get(moment).to_vec() {
            match visual {
                Visual::Lightning => {
                    strike(&mut self.commands, id, at, self.server.current_tick());
                }
                Visual::Particles {
                    particle,
                    count,
                    spread,
                } => self.each(id, |_, client, _, _| {
                    burst(client, particle.clone(), at, spread, count);
                }),
            }
        }
    }

    /// Shows them to one player. Lightning is for all who are there.
    fn show_one(&mut self, player: Entity, layer: Entity, moment: Moment) {
        for visual in self.visuals.get(moment).to_vec() {
            let Ok((mut client, at, _)) = self.clients.get_mut(player) else {
                return;
            };
            match visual {
                Visual::Lightning => {
                    let tick = self.server.current_tick();
                    strike(&mut self.commands, layer, at.0, tick);
                }
                Visual::Particles {
                    particle,
                    count,
                    spread,
                } => burst(&mut client, particle, at.0 + DVec3::Y, spread, count),
            }
        }
    }

    fn position(&self, player: Entity) -> Option<DVec3> {
        self.clients.get(player).ok().map(|(_, at, _)| at.0)
    }
}

#[derive(bevy_ecs::system::SystemParam)]
struct Happenings<'w, 's> {
    countdown: EventReader<'w, 's, CountdownTick>,
    started: EventReader<'w, 's, MatchStarted>,
    respawned: EventReader<'w, 's, PlayerRespawned>,
    died: EventReader<'w, 's, PlayerDied>,
    ended: EventReader<'w, 's, MatchEnded>,
    reached: EventReader<'w, 's, TimelineReached>,
    traps: EventReader<'w, 's, TrapTriggered>,
    levels: EventReader<'w, 's, LevelUp>,
}

fn match_events(
    mut events: Happenings,
    players: Query<&Player>,
    layers: Query<&EntityLayerId>,
    mut listeners: Listeners,
) {
    for event in events.countdown.read() {
        listeners.all(event.id, Cue::Countdown);
    }
    for event in events.started.read() {
        listeners.all(event.id, Cue::Start);
    }
    for event in events.respawned.read() {
        listeners.one(event.player, Cue::Respawn);
    }
    for event in events.died.read() {
        listeners.one(event.victim, Cue::Death);
        let killer = event.killer.filter(|killer| *killer != event.victim);
        if let Some(killer) = killer {
            listeners.one(killer, Cue::Kill);
        }
        if event.final_kill {
            if let Some(killer) = killer {
                listeners.one(killer, Cue::FinalKill);
            }
        }
        let moment = if event.final_kill {
            Moment::FinalKill
        } else {
            Moment::Kill
        };
        listeners.show(event.id, moment, event.position + DVec3::Y);
    }
    for event in events.ended.read() {
        for &(player, team) in &event.players {
            let won = event.winner == Some(team);
            listeners.one(player, if won { Cue::Win } else { Cue::Loss });
        }
    }
    for event in events.reached.read() {
        match event.step {
            TimelineStep::SuddenDeath => listeners.all(event.id, Cue::SuddenDeath),
            TimelineStep::BedsGone => listeners.all(event.id, Cue::BedsGone),
            TimelineStep::TimeUp => {}
            _ => listeners.all(event.id, Cue::Generators),
        }
    }
    for event in events.traps.read() {
        let tone = listeners.sounds.get(Cue::Trap);
        listeners.each(event.id, |player, client, position, _| {
            if players
                .get(player)
                .is_ok_and(|p| p.team == Some(event.team))
            {
                tell(client, position, tone);
            }
        });
    }
    for event in events.levels.read() {
        listeners.one(event.0, Cue::LevelUp);
        if let Ok(layer) = layers.get(event.0) {
            listeners.show_one(event.0, layer.0, Moment::LevelUp);
        }
    }
}

/// What others in the match hear and see of a player's doings. That player's
/// client has already played it; the 1.8 adapter adds what 1.8 leaves out.
fn doings(
    mut placed: EventReader<BlockPlaced>,
    mut broken: EventReader<BlockBroken>,
    mut beds: EventReader<BedBroken>,
    mut hurt: EventReader<PlayerHurt>,
    positions: Query<&Position>,
    players: Query<&Player>,
    mut listeners: Listeners,
) {
    for event in placed.read() {
        listeners.each(event.id, |player, client, _, _| {
            if player != event.player {
                client.play_sound(
                    placing(event.block),
                    SoundCategory::Block,
                    arena::center(event.pos),
                    1.0,
                    0.8,
                );
            }
        });
    }
    for event in broken.read() {
        listeners.each(event.id, |player, client, _, _| {
            if player != event.player {
                // This also shows the particles.
                client.write_packet(&WorldEventS2c {
                    event: BLOCK_BROKEN,
                    location: event.pos,
                    data: event.block.to_raw().into(),
                    disable_relative_volume: false,
                });
            }
        });
    }
    for event in beds.read() {
        let bed = listeners.matches.get(event.id).ok().map(|game| {
            let base = game.base(event.team);
            arena::center(base.bed.foot)
        });
        let [own_bed, bed_gone] = [Cue::OwnBed, Cue::Bed].map(|cue| listeners.sounds.get(cue));
        listeners.each(event.id, |player, client, position, _| {
            let own = players
                .get(player)
                .is_ok_and(|p| p.team == Some(event.team));
            tell(client, position, if own { own_bed } else { bed_gone });
        });
        if let Some(at) = bed {
            listeners.show(event.id, Moment::Bed, at + DVec3::Y * 0.5);
        }
    }
    for event in hurt.read() {
        let other = event.attacker.filter(|a| *a != event.victim);
        if let Some(shooter) = other.filter(|_| event.cause == Cause::Projectile) {
            listeners.one(shooter, Cue::ArrowHit);
        }
        if event.cause != Cause::Melee || !event.fresh || event.lethal {
            continue;
        }
        let Ok(at) = positions.get(event.victim) else {
            continue;
        };
        listeners.each(event.id, |player, client, _, _| {
            if player != event.victim {
                let sound = Sound::EntityPlayerHurt;
                client.play_sound(sound, SoundCategory::Player, at.0, 1.0, 1.0);
            }
        });
    }
}

/// Shows an item flying to a player, which clients play a sound for.
fn pickups(mut picked: EventReader<ItemPickedUp>, mut listeners: Listeners) {
    for event in picked.read() {
        if event.partial {
            // Older clients would remove the rest with the animation.
            if let Ok((mut client, at, _)) = listeners.clients.get_mut(event.player) {
                tell(&mut client, at.0, Some((Sound::EntityItemPickup, 1.0)));
            }
            continue;
        }
        let collector = listeners
            .clients
            .get(event.player)
            .map(|(_, _, id)| id.get());
        let Ok(collector) = collector else {
            continue;
        };
        listeners.each(event.id, |player, client, _, _| {
            let own = player == event.player;
            client.write_packet(&ItemPickupAnimationS2c {
                collected_entity_id: VarInt(event.dropped.get()),
                collector_entity_id: VarInt(if own { 0 } else { collector }),
                pickup_item_count: VarInt(event.count.into()),
            });
        });
    }
}

fn shopping(
    mut bought: EventReader<Purchased>,
    mut upgraded: EventReader<UpgradeBought>,
    mut refused: EventReader<PurchaseRefused>,
    mut locked: EventReader<ChestLocked>,
    mut listeners: Listeners,
) {
    for event in locked.read() {
        listeners.one(event.player, Cue::ChestLocked);
    }
    for event in refused.read() {
        if !matches!(event.refusal, Refusal::Unknown | Refusal::TooFar) {
            listeners.one(event.player, Cue::Refusal);
        }
    }
    for event in bought.read() {
        listeners.one(event.player, Cue::Purchase);
    }
    for event in upgraded.read() {
        listeners.one(event.player, Cue::Purchase);
    }
}

/// Clicks in menus and coming back to the lobby. Buying has its own sounds.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn menus(
    mut clicks: EventReader<ClickSlotEvent>,
    mut buys: EventReader<BuyRequest>,
    mut bought: EventReader<Purchased>,
    mut refused: EventReader<PurchaseRefused>,
    open: Query<&OpenInventory>,
    inventories: Query<&Inventory>,
    mut arrived: Query<(Entity, &Player, &mut Ears)>,
    mut listeners: Listeners,
) {
    // Free items come without a request.
    let buyers: Vec<_> = buys
        .read()
        .map(|request| request.player)
        .chain(bought.read().map(|event| event.player))
        .chain(refused.read().map(|event| event.player))
        .collect();
    for click in clicks.read().filter(|c| !buyers.contains(&c.client)) {
        let menu = open
            .get(click.client)
            .ok()
            .and_then(|open| inventories.get(open.entity).ok());
        if menu.is_some_and(|menu| menu.readonly) && click.window_id != 0 {
            listeners.one(click.client, Cue::Click);
        }
    }
    for (player, state, mut ears) in &mut arrived {
        let away = state.match_id.is_some();
        if ears.away && !away {
            listeners.one(player, Cue::Lobby);
        }
        ears.away = away;
    }
}

/// Whether a player was in a match a tick ago.
#[derive(Component, Default)]
struct Ears {
    away: bool,
}

fn add_ears(mut commands: Commands, players: Query<Entity, Added<Player>>) {
    for player in &players {
        commands.entity(player).insert(Ears::default());
    }
}

/// What everyone near hears of chests and of things that are shot or thrown.
/// Clients leave these sounds to the server.
fn world(
    mut opened: EventReader<ChestOpened>,
    mut closed: EventReader<ChestClosed>,
    mut launched: EventReader<ProjectileLaunched>,
    mut poured: EventReader<WaterPoured>,
    mut grown: EventReader<TowerGrown>,
    mut listeners: Listeners,
) {
    let opened = opened.read().map(|e| {
        let cue = if e.ender { Cue::EnderChest } else { Cue::Chest };
        (e.id, arena::center(e.pos), cue)
    });
    let closed = closed.read().map(|e| {
        let cue = if e.ender {
            Cue::EnderChestClosed
        } else {
            Cue::ChestClosed
        };
        (e.id, arena::center(e.pos), cue)
    });
    let launched = launched.read().map(|event| {
        let cue = match event.item {
            ItemKind::Arrow => Cue::Bow,
            ItemKind::FireCharge => Cue::Fireball,
            ItemKind::Tnt => Cue::Tnt,
            ItemKind::EnderPearl => Cue::EnderPearl,
            ItemKind::Egg => Cue::Egg,
            _ => Cue::Thrown,
        };
        (event.id, event.position, cue)
    });
    let grown = grown
        .read()
        .map(|e| (e.id, arena::center(e.pos), Cue::Tower));
    let all = opened.chain(closed).chain(launched).chain(grown);
    for (id, at, cue) in all {
        let tone = listeners.sounds.get(cue);
        listeners.each(id, |_, client, _, _| tell(client, at, tone));
    }
    for event in poured.read() {
        let tone = listeners.sounds.get(Cue::Water);
        listeners.each(event.id, |player, client, _, _| {
            if player != event.player {
                tell(client, arena::center(event.pos), tone);
            }
        });
    }
}

/// A slow beat while a player is close to death.
fn heartbeat(
    server: Res<Server>,
    sounds: Res<Sounds>,
    mut players: Query<(&mut Client, &Position, &Player), Without<Despawned>>,
) {
    if server.current_tick() % 20 != 0 {
        return;
    }
    for (mut client, position, player) in &mut players {
        if player.life == Life::Alive && player.health <= LOW_HEALTH {
            tell(&mut client, position.0, sounds.get(Cue::Heartbeat));
        }
    }
}

/// Fireworks over the winners while the results are up.
fn fireworks(
    server: Res<Server>,
    matches: Query<(Entity, &Match), Without<Despawned>>,
    players: Query<&Player>,
    mut listeners: Listeners,
) {
    let tick = server.current_tick();
    if tick % 20 != 10 {
        return;
    }
    for (id, game) in &matches {
        if !matches!(game.phase, Phase::Results(_)) {
            continue;
        }
        let Some(winner) = game.teams.iter().position(|team| !team.eliminated) else {
            continue;
        };
        for &player in &game.roster {
            if !players.get(player).is_ok_and(|p| p.team == Some(winner)) {
                continue;
            }
            let Some(at) = listeners.position(player) else {
                continue;
            };
            let sway = ((tick / 20) % 3 - 1) as f64 * 2.0;
            let high = at + DVec3::new(sway, 4.0, -sway);
            listeners.show(id, Moment::Win, high);
            listeners.all(id, Cue::Firework);
        }
    }
}

pub fn placing(block: BlockState) -> Sound {
    match block {
        BlockState::OAK_PLANKS => Sound::BlockWoodPlace,
        BlockState::TERRACOTTA | BlockState::OBSIDIAN => Sound::BlockStonePlace,
        _ => Sound::BlockWoolPlace,
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            add_ears,
            match_events,
            doings,
            pickups,
            shopping,
            menus,
            world,
            heartbeat,
            fireworks,
        )
            .chain()
            .in_set(super::LookSet::Show),
    );
}

#[cfg(test)]
mod tests;
