//! Sounds and particles that a client does not make by itself. Clients play
//! their own footsteps, the blocks they place and break, and their own pain.
//!
//! Every sound here has a counterpart on every release, which a test checks.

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
use super::player::{Life, Player};
use super::shop::BuyRequest;
use super::signals::*;
use super::stats::LevelUp;
use crate::arena;
use crate::config::TimelineStep;

pub const START: (Sound, f32) = (Sound::EntityPlayerLevelup, 1.0);
pub const COUNTDOWN: (Sound, f32) = (Sound::BlockNoteBlockHat, 1.0);
pub const RESPAWN: (Sound, f32) = (Sound::BlockNoteBlockPling, 1.5);
pub const WIN: (Sound, f32) = (Sound::EntityPlayerLevelup, 0.8);
pub const LOSS: (Sound, f32) = (Sound::EntityBlazeDeath, 0.8);
/// An enemy's bed went.
pub const BED: (Sound, f32) = (Sound::EntityEnderDragonGrowl, 1.0);
/// Your own bed went.
pub const OWN_BED: (Sound, f32) = (Sound::EntityWitherSpawn, 1.0);
pub const KILL: (Sound, f32) = (Sound::EntityExperienceOrbPickup, 1.0);
pub const FINAL_KILL: (Sound, f32) = (Sound::EntityLightningBoltThunder, 1.0);
pub const DEATH: (Sound, f32) = (Sound::EntityPlayerDeath, 1.0);
pub const PURCHASE: (Sound, f32) = (Sound::BlockNoteBlockPling, 2.0);
pub const REFUSAL: (Sound, f32) = (Sound::EntityVillagerNo, 1.0);
pub const TRAP: (Sound, f32) = (Sound::EntityEndermanTeleport, 0.5);
pub const TELEPORT: (Sound, f32) = (Sound::EntityEndermanTeleport, 1.0);
pub const LEVEL_UP: (Sound, f32) = (Sound::EntityPlayerLevelup, 1.2);
pub const CHEST: (Sound, f32) = (Sound::BlockChestOpen, 1.0);
pub const CHEST_CLOSED: (Sound, f32) = (Sound::BlockChestClose, 1.0);
pub const ENDER_CHEST: (Sound, f32) = (Sound::BlockEnderChestOpen, 1.0);
pub const ENDER_CHEST_CLOSED: (Sound, f32) = (Sound::BlockEnderChestClose, 1.0);
pub const CLICK: (Sound, f32) = (Sound::UiButtonClick, 1.0);
pub const HEARTBEAT: (Sound, f32) = (Sound::BlockNoteBlockBasedrum, 0.6);
pub const ARROW_HIT: (Sound, f32) = (Sound::EntityArrowHitPlayer, 1.0);
pub const FIREWORK: (Sound, f32) = (Sound::EntityFireworkRocketBlast, 1.0);
pub const SHOT: (Sound, f32) = (Sound::EntityArrowShoot, 1.0);
pub const FIREBALL: (Sound, f32) = (Sound::EntityGhastShoot, 1.0);
pub const FUSE: (Sound, f32) = (Sound::EntityTntPrimed, 1.0);
pub const THROWN_PEARL: (Sound, f32) = (Sound::EntityEnderPearlThrow, 0.4);
pub const THROWN_EGG: (Sound, f32) = (Sound::EntityEggThrow, 0.4);
pub const THROWN: (Sound, f32) = (Sound::EntitySnowballThrow, 0.4);

/// All of the above, for the check against old releases.
#[cfg(test)]
pub const ALL: [(Sound, f32); 29] = [
    START,
    COUNTDOWN,
    RESPAWN,
    WIN,
    LOSS,
    BED,
    OWN_BED,
    KILL,
    FINAL_KILL,
    DEATH,
    PURCHASE,
    REFUSAL,
    TRAP,
    TELEPORT,
    LEVEL_UP,
    CHEST,
    CLICK,
    HEARTBEAT,
    ARROW_HIT,
    FIREWORK,
    CHEST_CLOSED,
    ENDER_CHEST,
    ENDER_CHEST_CLOSED,
    SHOT,
    FIREBALL,
    FUSE,
    THROWN_PEARL,
    THROWN_EGG,
    THROWN,
];

const BLOCK_BROKEN: i32 = 2001;
/// Half-hearts at which the heart is heard.
const LOW_HEALTH: f32 = 6.0;

/// Plays a sound for one player only.
pub fn tell(client: &mut Client, position: DVec3, (sound, pitch): (Sound, f32)) {
    client.play_sound(sound, SoundCategory::Player, position, 1.0, pitch);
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
    matches: Query<'w, 's, &'static Match>,
    clients: Query<
        'w,
        's,
        (&'static mut Client, &'static Position, &'static EntityId),
        Without<Despawned>,
    >,
}

impl Listeners<'_, '_> {
    fn one(&mut self, player: Entity, sound: (Sound, f32)) {
        if let Ok((mut client, position, _)) = self.clients.get_mut(player) {
            tell(&mut client, position.0, sound);
        }
    }

    /// Runs for every player in the match.
    fn each(&mut self, id: Entity, mut hear: impl FnMut(Entity, &mut Client, DVec3, EntityId)) {
        let Ok(game) = self.matches.get(id) else {
            return;
        };
        for &player in &game.roster {
            if let Ok((mut client, position, entity_id)) = self.clients.get_mut(player) {
                hear(player, &mut client, position.0, *entity_id);
            }
        }
    }

    fn all(&mut self, id: Entity, sound: (Sound, f32)) {
        self.each(id, |_, client, position, _| tell(client, position, sound));
    }

    fn particles(&mut self, id: Entity, particle: Particle, at: DVec3, spread: f32, count: i32) {
        self.each(id, |_, client, _, _| {
            burst(client, particle.clone(), at, spread, count);
        });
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

fn match_events(mut events: Happenings, players: Query<&Player>, mut listeners: Listeners) {
    for event in events.countdown.read() {
        listeners.all(event.id, COUNTDOWN);
    }
    for event in events.started.read() {
        listeners.all(event.id, START);
    }
    for event in events.respawned.read() {
        listeners.one(event.player, RESPAWN);
    }
    for event in events.died.read() {
        listeners.one(event.victim, DEATH);
        let killer = event.killer.filter(|killer| *killer != event.victim);
        if let Some(killer) = killer {
            listeners.one(killer, KILL);
        }
        if event.final_kill {
            if let Some(killer) = killer {
                listeners.one(killer, FINAL_KILL);
            }
            let at = event.position + DVec3::Y;
            listeners.particles(event.id, Particle::LargeSmoke, at, 0.5, 20);
        }
    }
    for event in events.ended.read() {
        for &(player, team) in &event.players {
            let won = event.winner == Some(team);
            listeners.one(player, if won { WIN } else { LOSS });
        }
    }
    for event in events.reached.read() {
        match event.step {
            TimelineStep::SuddenDeath | TimelineStep::BedsGone => listeners.all(event.id, BED),
            TimelineStep::TimeUp => {}
            _ => listeners.all(event.id, CLICK),
        }
    }
    for event in events.traps.read() {
        listeners.each(event.id, |player, client, position, _| {
            if players
                .get(player)
                .is_ok_and(|p| p.team == Some(event.team))
            {
                tell(client, position, TRAP);
            }
        });
    }
    for event in events.levels.read() {
        listeners.one(event.0, LEVEL_UP);
        if let Some(at) = listeners.position(event.0) {
            if let Ok((mut client, ..)) = listeners.clients.get_mut(event.0) {
                burst(&mut client, Particle::HappyVillager, at + DVec3::Y, 0.8, 30);
            }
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
        listeners.each(event.id, |player, client, position, _| {
            let own = players
                .get(player)
                .is_ok_and(|p| p.team == Some(event.team));
            tell(client, position, if own { OWN_BED } else { BED });
            if let Some(at) = bed {
                burst(client, Particle::Explosion, at + DVec3::Y * 0.5, 0.6, 8);
            }
        });
    }
    for event in hurt.read() {
        let other = event.attacker.filter(|a| *a != event.victim);
        if let Some(shooter) = other.filter(|_| event.cause == Cause::Projectile) {
            listeners.one(shooter, ARROW_HIT);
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
            listeners.one(event.player, (Sound::EntityItemPickup, 1.0));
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
    mut listeners: Listeners,
) {
    for event in refused.read() {
        if !matches!(event.refusal, Refusal::Unknown | Refusal::TooFar) {
            listeners.one(event.player, REFUSAL);
        }
    }
    for event in bought.read() {
        listeners.one(event.player, PURCHASE);
    }
    for event in upgraded.read() {
        listeners.one(event.player, PURCHASE);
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
            listeners.one(click.client, CLICK);
        }
    }
    for (player, state, mut ears) in &mut arrived {
        let away = state.match_id.is_some();
        if ears.away && !away {
            listeners.one(player, TELEPORT);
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
    mut listeners: Listeners,
) {
    let opened = opened.read().map(|e| {
        let sound = if e.ender { ENDER_CHEST } else { CHEST };
        (e.id, arena::center(e.pos), sound)
    });
    let closed = closed.read().map(|e| {
        let sound = if e.ender {
            ENDER_CHEST_CLOSED
        } else {
            CHEST_CLOSED
        };
        (e.id, arena::center(e.pos), sound)
    });
    let launched = launched.read().map(|event| {
        let sound = match event.item {
            ItemKind::Arrow => SHOT,
            ItemKind::FireCharge => FIREBALL,
            ItemKind::Tnt => FUSE,
            ItemKind::EnderPearl => THROWN_PEARL,
            ItemKind::Egg => THROWN_EGG,
            _ => THROWN,
        };
        (event.id, event.position, sound)
    });
    for (id, at, sound) in opened.chain(closed).chain(launched) {
        listeners.each(id, |_, client, _, _| tell(client, at, sound));
    }
}

/// A slow beat while a player is close to death.
fn heartbeat(
    server: Res<Server>,
    mut players: Query<(&mut Client, &Position, &Player), Without<Despawned>>,
) {
    if server.current_tick() % 20 != 0 {
        return;
    }
    for (mut client, position, player) in &mut players {
        if player.life == Life::Alive && player.health <= LOW_HEALTH {
            tell(&mut client, position.0, HEARTBEAT);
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
            listeners.particles(id, Particle::Firework, high, 0.3, 40);
            listeners.all(id, FIREWORK);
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
