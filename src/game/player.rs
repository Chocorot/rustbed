//! A player: where they are in the game, and moving, spawning and dying.

use valence::brand::SetBrand;
use valence::entity::attributes::{EntityAttribute, EntityAttributes};
use valence::entity::living::Health;
use valence::entity::OnGround;
use valence::event_loop::EventLoopUpdate;
use valence::inventory::{HeldItem, OpenInventory};
use valence::movement::MovementEvent;
use valence::prelude::bevy_ecs::query::QueryData;
use valence::prelude::*;
use valence::protocol::packets::play::HealthUpdateS2c;
use valence::protocol::status_effects::StatusEffect;
use valence::protocol::{VarInt, WritePacket};

use super::combat::{self, Cause, Hurt};
use super::commands::{Args, CommandAppExt, CommandInvoked, CommandSpec, Permission, Reply};
use super::effects::Effects;
use super::map_menu;
use super::matches::{Match, MatchId};
use super::reconnect::{Departures, Leaver};
use super::signals::{ItemPickedUp, PlayerDied, PlayerRespawned, RespawnCountdown};
use super::timer::Timer;
use super::{drops, items, physics, GameSet, Layers};
use crate::config::{Currency, Gameplay, Menus, Say, Texts};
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
    /// Out for good, or, without a team, only here to watch.
    Eliminated,
    /// To be placed over a match, to watch it.
    ComingToWatch(Timer),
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
    /// Started to sprint since the last swing, so a hit of that swing does not
    /// use this sprint up.
    pub sprint_renewed: bool,
    pub block_slot: Option<u16>,
    pub fall_peak: f64,
    /// The last height in the air, which is where a fall ends. The step from
    /// there onto the ground does not count, as in vanilla.
    pub fall_end: f64,
    /// The longest fall that ended since the last tick, in blocks.
    pub landed: f64,
    pub digging: Option<(BlockPos, i64)>,
    /// The part of that block broken off in a tick when the dig started.
    pub dig_speed: f64,
    /// Thrown by an explosion and not landed yet, which softens the fall.
    pub blown: bool,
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
            sprint_renewed: false,
            block_slot: None,
            fall_peak: 0.0,
            fall_end: 0.0,
            landed: 0.0,
            digging: None,
            dig_speed: 0.0,
            blown: false,
        }
    }
}

impl Player {
    pub fn seat(&self) -> Option<Seat> {
        let id = self.match_id?;
        self.team.map(|team| Seat { id, team })
    }

    /// Whether the player only watches the match and never had a place in it.
    pub fn watching(&self) -> bool {
        let over_it = matches!(self.life, Life::Eliminated | Life::ComingToWatch(_));
        self.match_id.is_some() && self.team.is_none() && over_it
    }

    /// Forgets the fall so far: it starts anew from this height.
    pub fn restart_fall(&mut self, y: f64) {
        self.fall_peak = y;
        self.fall_end = y;
        self.landed = 0.0;
    }

    /// The seat of a player who is in the game right now.
    pub fn alive(&self) -> Option<Seat> {
        self.seat().filter(|_| self.life == Life::Alive)
    }
}

#[derive(QueryData)]
#[query_data(mutable)]
pub struct PlayerQuery {
    pub entity: Entity,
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
    entry.player.restart_fall(position[1]);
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
    if cause == Cause::Operator {
        entry.player.attackers.clear();
    }
    let recent: Vec<_> = entry
        .player
        .attackers
        .iter()
        .filter(|(_, at)| tick - at <= window)
        .map(|(attacker, _)| *attacker)
        .collect();
    // One's own TNT does not take the kill from an enemy.
    let enemy = attacker.filter(|&attacker| attacker != entity);
    let killer = enemy.or(recent.last().copied()).or(attacker);
    entry.player.life = if respawns {
        Life::Respawning(Timer::after(tick, gameplay.rounds.respawn_ticks))
    } else {
        Life::Eliminated
    };
    entry.player.attackers.clear();
    entry.player.digging = None;
    entry.player.blown = false;
    combat::clear_block(entry);
    let position = entry.position.0;
    let resources = carried(&entry.inventory, &entry.cursor.0);
    items::clear(entry);
    commands.entity(entity).remove::<OpenInventory>();
    // Those out for good keep a body of sorts, to use their items with.
    *entry.mode = if respawns {
        GameMode::Spectator
    } else {
        GameMode::Adventure
    };
    watch_from_above(entry, game);
    send_health(&mut entry.client, gameplay.combat.health);
    PlayerDied {
        id: seat.id,
        victim: entity,
        killer,
        cause,
        final_kill: !respawns,
        assists: recent.into_iter().filter(|a| Some(*a) != killer).collect(),
        position,
        resources,
    }
}

/// The resources among a player's things.
pub fn carried(inventory: &Inventory, cursor: &ItemStack) -> Vec<(ItemKind, u16)> {
    [
        Currency::Iron,
        Currency::Gold,
        Currency::Diamond,
        Currency::Emerald,
    ]
    .into_iter()
    .map(|currency| {
        let kind = items::currency(currency);
        let held = if cursor.item == kind {
            cursor.count.max(0) as u16
        } else {
            0
        };
        (kind, items::balance(inventory, kind) + held)
    })
    .filter(|(_, count)| *count > 0)
    .collect()
}

/// Puts someone who is out of the game over the map, looking down at it.
pub fn watch_from_above(entry: &mut PlayerQueryItem, game: &Match) {
    entry.look.pitch = 60.0;
    teleport(entry, game.map.spectator_spawn);
}

/// Gives the resources of the dead to their killer. Without one they lie where
/// the victim was, or are lost in the void.
fn spoils(
    mut commands: Commands,
    mut died: EventReader<PlayerDied>,
    mut players: Query<PlayerQuery, Without<Despawned>>,
    mut picked: EventWriter<ItemPickedUp>,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
) {
    for death in died.read() {
        let mut killer = death
            .killer
            .filter(|&killer| killer != death.victim)
            .and_then(|killer| players.get_mut(killer).ok())
            .filter(|entry| entry.player.alive().is_some_and(|seat| seat.id == death.id));
        for &(item, count) in &death.resources {
            let mut left = count;
            while left > 0 {
                let stack = left.min(item.max_stack() as u16) as i8;
                left -= stack as u16;
                let spare = match &mut killer {
                    Some(entry) => {
                        let spare = items::store(&mut entry.inventory, item, stack);
                        if spare < stack {
                            picked.send(ItemPickedUp {
                                id: death.id,
                                player: death.killer.expect("found above"),
                                dropped: Default::default(),
                                item,
                                count: stack - spare,
                                partial: true,
                            });
                        }
                        spare
                    }
                    None => stack,
                };
                // What does not fit drops at the killer's feet.
                let at = match &killer {
                    Some(entry) => entry.position.0,
                    None if death.cause == Cause::Void => continue,
                    None => death.position,
                };
                if spare > 0 {
                    let until = server.current_tick() + gameplay.rounds.pickup_delay_ticks;
                    let stack = ItemStack::new(item, spare, None);
                    drops::spawn(&mut commands, death.id, at + DVec3::Y * 0.5, stack, until);
                }
            }
        }
    }
}

/// Moves a player to the waiting area of a match. They arrive on the next tick.
pub fn enter_match(entry: &mut PlayerQueryItem, id: MatchId, tick: i64) {
    entry.player.match_id = Some(id);
    entry.player.life = Life::Joining(Timer::after(tick, 1));
    set_layer(entry, id);
}

/// Moves a player over a match, to watch it without a place in it. The match
/// must list them in `watchers`.
pub fn watch(
    commands: &mut Commands,
    entity: Entity,
    entry: &mut PlayerQueryItem,
    id: MatchId,
    tick: i64,
) {
    commands.entity(entity).remove::<OpenInventory>();
    combat::clear_block(entry);
    *entry.player = Player {
        match_id: Some(id),
        life: Life::ComingToWatch(Timer::after(tick, 1)),
        ..Player::default()
    };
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
    client: &'static mut Client,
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
    texts: Res<Texts>,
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
        entry.client.set_brand(&texts.say(Say::Name, &[]));
        commands.entity(entry.entity).insert((
            Player::default(),
            valence::equipment::EquipmentInventorySync,
        ));
    }
}

/// Positions beyond this are refused, as in vanilla. Valence would panic over
/// chunks at the end of the numbers.
const FARTHEST: f64 = 3e7;

/// Puts a client back that says it is impossibly far away.
fn refuse_far(mut moves: EventReader<MovementEvent>, mut clients: Query<&mut Position>) {
    let far = |position: DVec3| position.abs().max_element() > FARTHEST;
    for event in moves.read() {
        if far(event.position) && !far(event.old_position) {
            if let Ok(mut position) = clients.get_mut(event.client) {
                position.0 = event.old_position;
            }
        }
    }
}

/// `/lobby` and `/leave` leave a queue or a match. `/rejoin` goes back to it.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
pub(super) fn leave_command(
    mut commands: Commands,
    texts: Res<Texts>,
    server: Res<Server>,
    layers: Res<Layers>,
    mut invoked: EventReader<CommandInvoked>,
    mut players: Query<(PlayerQuery, &Username, Option<&items::Gear>), Without<Despawned>>,
    mut departures: Departures,
    mut replies: EventWriter<Reply>,
) {
    for command in invoked.read().filter(|c| c.name == "lobby") {
        let Some(entity) = command.sender.player() else {
            continue;
        };
        if let Ok((mut entry, name, gear)) = players.get_mut(entity) {
            let tick = server.current_tick();
            let leaver = Leaver {
                entity,
                name: &name.0,
                player: &entry.player,
                position: entry.position.0,
                inventory: &entry.inventory,
                cursor: &entry.cursor.0,
                gear: gear.copied().unwrap_or_default(),
                returns: true,
            };
            let kept = departures.leave(&leaver, tick);
            return_to_lobby(&mut commands, entity, &mut entry, layers.lobby, tick);
            if let Some(ticks) = kept {
                let text = texts.say(Say::MsgRejoin, &[("seconds", &(ticks / 20))]);
                replies.send(Reply::to_player(entity, text));
            }
        }
    }
}

/// Keeps players who are not in the game where they belong, and reports the
/// falls of those who are.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn watch_falls(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    lobby: Res<Lobby>,
    matches: Query<&Match, Without<Despawned>>,
    mut players: Query<(Entity, PlayerQuery), Without<Despawned>>,
    chunks: Query<&ChunkLayer>,
    effects: Query<&Effects>,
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
                    continue;
                }
                let feet = entry.position.0;
                let cushioned = chunks
                    .get(entry.layer.0)
                    .is_ok_and(|chunk| physics::breaks_fall(chunk, feet));
                if cushioned {
                    entry.player.restart_fall(y);
                    entry.player.blown = false;
                }
                let jump = effects
                    .get(entity)
                    .map_or(0, |effects| effects.level(StatusEffect::JumpBoost));
                if let Some(amount) = fall(&mut entry, &gameplay, jump, tick) {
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
                watch_from_above(&mut entry, game);
            }
            _ => {}
        }
    }
}

/// Takes whoever walks into a gate of the lobby to where it leads.
fn pass_gates(lobby: Res<Lobby>, mut players: Query<PlayerQuery, Without<Despawned>>) {
    if lobby.places.gates.is_empty() {
        return;
    }
    for mut entry in &mut players {
        if entry.player.life != Life::Lobby {
            continue;
        }
        let feet = entry.position.0;
        let mut gates = lobby.places.gates.iter();
        if let Some(gate) = gates.find(|gate| gate.touches(feet)) {
            entry.look.yaw = gate.leads.yaw;
            entry.look.pitch = 0.0;
            teleport(&mut entry, gate.leads.at.into());
        }
    }
}

/// Follows falls, for every packet: a tick may bring several, and the last
/// height in the air decides.
fn follow_falls(mut moves: EventReader<MovementEvent>, mut players: Query<&mut Player>) {
    for event in moves.read() {
        let Ok(mut player) = players.get_mut(event.client) else {
            continue;
        };
        let y = event.position.y;
        if event.on_ground {
            let fell = player.fall_peak - player.fall_end;
            player.landed = player.landed.max(fell);
            player.fall_peak = y;
        } else {
            player.fall_peak = player.fall_peak.max(y);
        }
        player.fall_end = y;
    }
}

/// The damage of a fall that ended since the last tick.
fn fall(entry: &mut PlayerQueryItem, gameplay: &Gameplay, jump: u8, tick: i64) -> Option<f32> {
    let fell = std::mem::take(&mut entry.player.landed);
    if fell <= 0.0 {
        return None;
    }
    let safe = gameplay.combat.safe_fall_blocks + f64::from(jump);
    let mut damage = (fell - safe).ceil() as f32;
    if std::mem::take(&mut entry.player.blown) {
        damage *= gameplay.combat.explosion_fall_multiplier;
    }
    (damage > 0.0 && tick >= entry.player.protected_until).then_some(damage)
}

fn arrive(
    server: Res<Server>,
    menus: Res<Menus>,
    gameplay: Res<Gameplay>,
    lobby: Res<Lobby>,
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
                    map_menu::waiting_kit(&mut entry, &menus);
                }
            }
            Life::ComingToWatch(timer) if timer.done(tick) => {
                let id = entry.player.match_id.expect("watching a match");
                if let Ok(game) = matches.get(id) {
                    entry.player.life = Life::Eliminated;
                    settle(&mut entry, game.map.spectator_spawn, &gameplay);
                    entry.look.pitch = 60.0;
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

fn respawn_countdown(
    server: Res<Server>,
    players: Query<(Entity, &Player), Without<Despawned>>,
    mut countdown: EventWriter<RespawnCountdown>,
) {
    let tick = server.current_tick();
    for (entity, player) in &players {
        let (Life::Respawning(timer), Some(seat)) = (player.life, player.seat()) else {
            continue;
        };
        if timer.left(tick) % 20 == 0 && !timer.done(tick) {
            countdown.send(RespawnCountdown {
                id: seat.id,
                player: entity,
                seconds: timer.seconds_left(tick),
            });
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    let lobby = CommandSpec::new("lobby", Permission::Player, Args::Nothing);
    app.add_command(lobby.aliases(&[("l", ""), ("hub", ""), ("leave", "")]))
        .add_systems(EventLoopUpdate, (refuse_far, follow_falls).chain())
        .add_systems(
            Update,
            (
                // Disconnected players must be gone before anything looks at them.
                (despawn_disconnected_clients, join)
                    .chain()
                    .in_set(GameSet::Input),
                leave_command.in_set(GameSet::Act),
                (watch_falls, pass_gates).chain().in_set(GameSet::Simulate),
                (spoils, respawn_countdown)
                    .in_set(GameSet::Lifecycle)
                    .before(LifeSystems),
                (arrive, respawn)
                    .chain()
                    .in_set(LifeSystems)
                    .in_set(GameSet::Lifecycle),
            ),
        );
}

#[cfg(test)]
mod tests;
