//! A player: where they are in the game, and moving, spawning and dying.

use valence::entity::attributes::{EntityAttribute, EntityAttributes};
use valence::entity::living::Health;
use valence::entity::OnGround;
use valence::inventory::{HeldItem, OpenInventory};
use valence::prelude::bevy_ecs::query::QueryData;
use valence::prelude::*;
use valence::protocol::packets::play::HealthUpdateS2c;
use valence::protocol::{VarInt, WritePacket};

use super::combat::{self, Cause, Hurt};
use super::commands::{CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply};
use super::items;
use super::map_menu;
use super::matches::{Maps, Match, MatchId};
use super::signals::{PlayerDied, PlayerRespawned};
use super::timer::Timer;
use super::{GameSet, Layers};
use crate::config::{Gameplay, Settings};
use crate::map::Base;
use crate::maps::Lobby;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Life {
    #[default]
    Lobby,
    /// To be placed in the lobby.
    Arriving(Timer),
    /// To be placed in the waiting area of a match.
    Joining(Timer),
    Waiting,
    /// To be placed at their base at the start of a match.
    Spawning(Timer),
    Alive,
    Respawning(Timer),
    Eliminated,
}

/// A player's place in a match that has started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub id: MatchId,
    pub team: usize,
}

#[derive(Component)]
pub struct Player {
    /// The match the player waits or plays in.
    pub match_id: Option<MatchId>,
    /// Set when that match starts.
    pub team: Option<usize>,
    pub life: Life,
    pub health: f32,
    pub hurt_until: i64,
    pub protected_until: i64,
    pub last_damage: f32,
    /// Who hurt the player in this life, and when.
    pub attackers: Vec<(Entity, i64)>,
    pub sprinting: bool,
    pub block_slot: Option<u16>,
    pub fall_peak: f64,
    pub digging: Option<(BlockPos, i64)>,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            match_id: None,
            team: None,
            life: Life::Lobby,
            health: Gameplay::default().combat.health,
            hurt_until: 0,
            protected_until: 0,
            last_damage: 0.0,
            attackers: Vec::new(),
            sprinting: false,
            block_slot: None,
            fall_peak: 0.0,
            digging: None,
        }
    }
}

impl Player {
    pub fn seat(&self) -> Option<Seat> {
        let id = self.match_id?;
        self.team.map(|team| Seat { id, team })
    }

    /// The seat of a player who is in the game right now.
    pub fn alive(&self) -> Option<Seat> {
        self.seat().filter(|_| self.life == Life::Alive)
    }
}

#[derive(QueryData)]
#[query_data(mutable)]
pub struct PlayerQuery {
    pub client: &'static mut Client,
    pub player: &'static mut Player,
    pub position: &'static mut Position,
    pub mode: &'static mut GameMode,
    pub inventory: &'static mut Inventory,
    pub cursor: &'static mut CursorItem,
    pub held: &'static mut HeldItem,
    pub look: &'static mut Look,
    pub entity_id: &'static valence::entity::EntityId,
    pub ground: &'static OnGround,
    pub flags: &'static mut valence::entity::living::LivingFlags,
    pub entity_flags: &'static valence::entity::entity::Flags,
    pub layer: &'static mut EntityLayerId,
    pub chunks: &'static mut VisibleChunkLayer,
    pub entities: &'static mut VisibleEntityLayers,
}

/// Arrivals and respawns, which happen before matches are judged.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LifeSystems;

/// Moves a player to another world. Valence sends the respawn packet for this
/// after the teleports of the same tick, and a respawn puts the client at 0, 0
/// with an empty inventory. Set the position and items on the next tick.
pub fn set_layer(entry: &mut PlayerQueryItem, layer: Entity) {
    if entry.chunks.0 == layer {
        return;
    }
    // Valence skips a teleport to the position it last sent, so change it once
    // here to make sure that the next one is sent.
    entry.position.0.y += 1.0;
    entry.layer.0 = layer;
    entry.chunks.0 = layer;
    entry.entities.0.clear();
    entry.entities.0.insert(layer);
}

pub fn teleport(entry: &mut PlayerQueryItem, position: [f64; 3]) {
    entry.position.set(position);
    entry.player.fall_peak = position[1];
    entry.client.set_velocity(Vec3::ZERO);
}

pub fn send_health(client: &mut Client, health: f32) {
    client.write_packet(&HealthUpdateS2c {
        health,
        food: VarInt(20),
        food_saturation: 5.0,
    });
}

/// Puts a player at their base with a new life.
pub fn spawn(entry: &mut PlayerQueryItem, base: &Base, gameplay: &Gameplay, tick: i64) {
    let health = gameplay.combat.health;
    entry.player.life = Life::Alive;
    entry.player.health = health;
    entry.player.protected_until = tick + gameplay.combat.spawn_protection_ticks;
    entry.player.hurt_until = tick;
    entry.player.last_damage = 0.0;
    entry.player.attackers.clear();
    entry.player.sprinting = false;
    entry.player.digging = None;
    combat::clear_block(entry);
    entry.look.yaw = base.yaw;
    entry.look.pitch = 0.0;
    *entry.mode = GameMode::Survival;
    teleport(entry, base.spawn);
    items::clear(entry);
    items::starting_kit(entry);
    send_health(&mut entry.client, health);
}

/// Takes a life. This is the only way to die.
#[allow(clippy::too_many_arguments)] // What a death touches.
pub fn die(
    commands: &mut Commands,
    entity: Entity,
    entry: &mut PlayerQueryItem,
    game: &Match,
    cause: Cause,
    attacker: Option<Entity>,
    gameplay: &Gameplay,
    tick: i64,
) -> PlayerDied {
    let seat = entry.player.seat().expect("a dying player is in a match");
    let respawns = game.teams[seat.team].bed;
    let window = gameplay.combat.kill_credit_ticks;
    let recent: Vec<_> = entry
        .player
        .attackers
        .iter()
        .filter(|(_, at)| tick - at <= window)
        .map(|(attacker, _)| *attacker)
        .collect();
    let killer = attacker.or_else(|| recent.last().copied());
    entry.player.life = if respawns {
        Life::Respawning(Timer::after(tick, gameplay.rounds.respawn_ticks))
    } else {
        Life::Eliminated
    };
    entry.player.attackers.clear();
    entry.player.digging = None;
    combat::clear_block(entry);
    items::clear(entry);
    commands.entity(entity).remove::<OpenInventory>();
    *entry.mode = GameMode::Spectator;
    teleport(entry, game.base(seat.team).spawn);
    send_health(&mut entry.client, gameplay.combat.health);
    PlayerDied {
        id: seat.id,
        victim: entity,
        killer,
        cause,
        final_kill: !respawns,
        assists: recent.into_iter().filter(|a| Some(*a) != killer).collect(),
    }
}

/// Moves a player to the waiting area of a match. They arrive on the next tick.
pub fn enter_match(entry: &mut PlayerQueryItem, id: MatchId, tick: i64) {
    entry.player.match_id = Some(id);
    entry.player.life = Life::Joining(Timer::after(tick, 1));
    set_layer(entry, id);
}

pub fn return_to_lobby(
    commands: &mut Commands,
    entity: Entity,
    entry: &mut PlayerQueryItem,
    lobby: Entity,
    tick: i64,
) {
    commands.entity(entity).remove::<OpenInventory>();
    combat::clear_block(entry);
    *entry.player = Player {
        life: Life::Arriving(Timer::after(tick, 1)),
        ..Player::default()
    };
    set_layer(entry, lobby);
}

/// Gives a player who has just changed world their place and items.
fn settle(entry: &mut PlayerQueryItem, position: [f64; 3], gameplay: &Gameplay) {
    items::clear(entry);
    *entry.mode = GameMode::Adventure;
    teleport(entry, position);
    send_health(&mut entry.client, gameplay.combat.health);
}

#[derive(QueryData)]
#[query_data(mutable)]
struct JoiningClient {
    entity: Entity,
    layer: &'static mut EntityLayerId,
    chunks: &'static mut VisibleChunkLayer,
    entities: &'static mut VisibleEntityLayers,
    position: &'static mut Position,
    look: &'static mut Look,
    mode: &'static mut GameMode,
    attributes: &'static mut EntityAttributes,
    health: &'static mut Health,
}

fn join(
    mut commands: Commands,
    layers: Res<Layers>,
    lobby: Res<Lobby>,
    gameplay: Res<Gameplay>,
    mut clients: Query<JoiningClient, Added<Client>>,
) {
    for mut entry in &mut clients {
        entry.layer.0 = layers.lobby;
        entry.chunks.0 = layers.lobby;
        entry.entities.0.insert(layers.lobby);
        entry.position.set(lobby.spawn);
        entry.look.yaw = lobby.yaw;
        *entry.mode = GameMode::Adventure;
        entry.health.0 = gameplay.combat.health; // Valence starts players at 14.
        entry.attributes.set_base_value(
            EntityAttribute::GenericAttackSpeed,
            gameplay.speeds.attack_speed,
        );
        commands.entity(entry.entity).insert((
            Player::default(),
            valence::equipment::EquipmentInventorySync,
        ));
    }
}

/// `/lobby` leaves a queue or forfeits a match.
pub(super) fn leave_command(
    mut commands: Commands,
    server: Res<Server>,
    layers: Res<Layers>,
    mut invoked: EventReader<CommandInvoked>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read().filter(|c| c.name == "lobby") {
        let Some(entity) = command.sender.player() else {
            continue;
        };
        if let Ok(mut entry) = players.get_mut(entity) {
            let tick = server.current_tick();
            return_to_lobby(&mut commands, entity, &mut entry, layers.lobby, tick);
            replies.send(Reply::to_player(entity, "Returned to the Bed Wars lobby."));
        }
    }
}

/// Keeps players who are not in the game where they belong, and reports the
/// falls of those who are.
fn watch_falls(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    lobby: Res<Lobby>,
    matches: Query<&Match, Without<Despawned>>,
    mut players: Query<(Entity, PlayerQuery), Without<Despawned>>,
    mut hurts: EventWriter<Hurt>,
) {
    let tick = server.current_tick();
    for (entity, mut entry) in &mut players {
        let y = entry.position.0.y;
        let game = entry.player.match_id.and_then(|id| matches.get(id).ok());
        match (entry.player.life, game) {
            (Life::Lobby, _) if y < lobby.void_height => teleport(&mut entry, lobby.spawn),
            (Life::Waiting, Some(game)) if y < game.map.waiting_spawn[1] - 8.0 => {
                teleport(&mut entry, game.map.waiting_spawn);
            }
            (Life::Alive, Some(game)) if game.playing() => {
                if y < game.map.void_height {
                    hurts.send(Hurt::lethal(entity, Cause::Void));
                } else if let Some(amount) = fall(&mut entry, &gameplay, tick) {
                    hurts.send(Hurt {
                        victim: entity,
                        attacker: None,
                        cause: Cause::Fall,
                        amount,
                        knockback: None,
                    });
                }
            }
            (Life::Respawning(_) | Life::Eliminated, Some(game)) if y < game.map.void_height => {
                let team = entry.player.team.expect("the match has started");
                teleport(&mut entry, game.base(team).spawn);
            }
            _ => {}
        }
    }
}

/// Follows a fall. Returns the damage when it ends.
fn fall(entry: &mut PlayerQueryItem, gameplay: &Gameplay, tick: i64) -> Option<f32> {
    let y = entry.position.0.y;
    if !entry.ground.0 {
        entry.player.fall_peak = entry.player.fall_peak.max(y);
        return None;
    }
    let damage = (entry.player.fall_peak - y - gameplay.combat.safe_fall_blocks).ceil() as f32;
    entry.player.fall_peak = y;
    (damage > 0.0 && tick >= entry.player.protected_until).then_some(damage)
}

fn arrive(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    lobby: Res<Lobby>,
    maps: Res<Maps>,
    settings: Res<Settings>,
    matches: Query<&Match, Without<Despawned>>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
) {
    let tick = server.current_tick();
    for mut entry in &mut players {
        match entry.player.life {
            Life::Arriving(timer) if timer.done(tick) => {
                entry.player.life = Life::Lobby;
                entry.look.yaw = lobby.yaw;
                entry.look.pitch = 0.0;
                settle(&mut entry, lobby.spawn, &gameplay);
            }
            Life::Joining(timer) if timer.done(tick) => {
                let id = entry.player.match_id.expect("joining a match");
                if let Ok(game) = matches.get(id) {
                    entry.player.life = Life::Waiting;
                    settle(&mut entry, game.map.waiting_spawn, &gameplay);
                    map_menu::waiting_kit(&mut entry, game, &maps, &settings);
                }
            }
            _ => {}
        }
    }
}

fn respawn(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    mut players: Query<(Entity, PlayerQuery), Without<Despawned>>,
    mut respawned: EventWriter<PlayerRespawned>,
) {
    let tick = server.current_tick();
    for (entity, mut entry) in &mut players {
        let (Life::Spawning(timer) | Life::Respawning(timer)) = entry.player.life else {
            continue;
        };
        let Some(seat) = entry.player.seat().filter(|_| timer.done(tick)) else {
            continue;
        };
        let Some(game) = matches.get(seat.id).ok().filter(|game| game.playing()) else {
            continue;
        };
        let again = matches!(entry.player.life, Life::Respawning(_));
        spawn(&mut entry, game.base(seat.team), &gameplay, tick);
        if again {
            respawned.send(PlayerRespawned {
                id: seat.id,
                player: entity,
            });
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_command(CommandSpec::simple("lobby", "/lobby", Permission::Everyone))
        .add_systems(
            Update,
            (
                // Disconnected players must be gone before anything looks at them.
                (despawn_disconnected_clients, join)
                    .chain()
                    .in_set(GameSet::Input),
                leave_command.in_set(GameSet::Act),
                watch_falls.in_set(GameSet::Simulate),
                (arrive, respawn)
                    .chain()
                    .in_set(LifeSystems)
                    .in_set(GameSet::Lifecycle),
            ),
        );
}

#[cfg(test)]
mod tests;
