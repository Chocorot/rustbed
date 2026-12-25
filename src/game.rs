use std::collections::{HashSet, VecDeque};

use valence::entity::attributes::{EntityAttribute, EntityAttributes};
use valence::entity::living::Health;
use valence::entity::OnGround;
use valence::event_loop::EventLoopUpdate;
use valence::inventory::{HeldItem, OpenInventory};
use valence::prelude::bevy_ecs::query::QueryData;
use valence::prelude::*;
use valence::protocol::packets::play::HealthUpdateS2c;
use valence::protocol::{VarInt, WritePacket};

use crate::arena::{self, Base, Layers, Mode, LOBBY, VOID_HEIGHT};

mod combat;
mod commands;
mod shop;
mod sounds;

pub const MAX_PLAYERS: usize = 128;
const START_DELAY: i64 = 200;
const RESET_DELAY: i64 = 120;
const RESPAWN_DELAY: i64 = 100;
const PLAY_TIMEOUT: i64 = 20 * 60 * 25;
const STARTING_HEALTH: f32 = 20.0;
const TOOL_SLOT: u16 = 36;

pub struct GamePlugin {
    pub development: bool,
}

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Matches::new(self.development))
            .add_systems(Startup, (arena::setup, shop::setup))
            .add_systems(
                Update,
                (
                    despawn_disconnected_clients,
                    join_players,
                    commands::dispatch,
                    shop::interact,
                    shop::click,
                    combat::inputs,
                    combat::fight,
                    tick_matches,
                    shop::close,
                    shop::pick_up,
                    shop::drops,
                )
                    .chain(),
            )
            .add_systems(EventLoopUpdate, (combat::place_blocks, combat::dig).chain());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Waiting,
    Playing { started: i64 },
    Results { reset_at: i64 },
}

#[derive(Default)]
struct Team {
    bed: bool,
    forge: bool,
    sharpness: bool,
}

struct Round {
    phase: Phase,
    queue: VecDeque<Entity>,
    countdown: Option<i64>,
    teams: [Team; 8],
    placed: HashSet<BlockPos>,
}

impl Default for Round {
    fn default() -> Self {
        Self {
            phase: Phase::Waiting,
            queue: VecDeque::new(),
            countdown: None,
            teams: Default::default(),
            placed: HashSet::new(),
        }
    }
}

#[derive(Resource)]
struct Matches {
    development: bool,
    rounds: [Round; 5],
}

impl Matches {
    fn new(development: bool) -> Self {
        Self {
            development,
            rounds: Default::default(),
        }
    }

    fn round(&self, mode: Mode) -> &Round {
        &self.rounds[mode.index()]
    }

    fn round_mut(&mut self, mode: Mode) -> &mut Round {
        &mut self.rounds[mode.index()]
    }

    fn leave_queue(&mut self, entity: Entity) {
        for round in &mut self.rounds {
            round.queue.retain(|candidate| *candidate != entity);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Life {
    #[default]
    Lobby,
    /// Waiting to be placed in the lobby on the given tick.
    Arriving(i64),
    Alive,
    Respawning(i64),
    Eliminated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seat {
    mode: Mode,
    team: usize,
}

#[derive(Component)]
struct Player {
    seat: Option<Seat>,
    life: Life,
    health: f32,
    hurt_until: i64,
    protected_until: i64,
    last_damage: f32,
    sprinting: bool,
    block_slot: Option<u16>,
    fall_peak: f64,
    digging: Option<(BlockPos, i64)>,
    sidebar: Vec<String>,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            seat: None,
            life: Life::Lobby,
            health: STARTING_HEALTH,
            hurt_until: 0,
            protected_until: 0,
            last_damage: 0.0,
            sprinting: false,
            block_slot: None,
            fall_peak: 0.0,
            digging: None,
            sidebar: Vec::new(),
        }
    }
}

impl Player {
    fn alive(&self) -> Option<Seat> {
        self.seat.filter(|_| self.life == Life::Alive)
    }
}

#[derive(QueryData)]
#[query_data(mutable)]
struct PlayerQuery {
    client: &'static mut Client,
    player: &'static mut Player,
    position: &'static mut Position,
    mode: &'static mut GameMode,
    inventory: &'static mut Inventory,
    cursor: &'static mut CursorItem,
    held: &'static mut HeldItem,
    look: &'static mut Look,
    entity_id: &'static valence::entity::EntityId,
    ground: &'static OnGround,
    flags: &'static mut valence::entity::living::LivingFlags,
    entity_flags: &'static valence::entity::entity::Flags,
    layer: &'static mut EntityLayerId,
    chunks: &'static mut VisibleChunkLayer,
    entities: &'static mut VisibleEntityLayers,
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
    mode: &'static mut GameMode,
    attributes: &'static mut EntityAttributes,
    health: &'static mut Health,
}

type RoundPlayers<'w, 's> =
    Query<'w, 's, (Entity, PlayerQuery), (Without<Despawned>, Without<shop::Drop>)>;

fn join_players(
    mut commands: Commands,
    layers: Res<Layers>,
    mut clients: Query<JoiningClient, Added<Client>>,
) {
    for mut entry in &mut clients {
        entry.layer.0 = layers.lobby;
        entry.chunks.0 = layers.lobby;
        entry.entities.0.insert(layers.lobby);
        entry.position.set(LOBBY);
        *entry.mode = GameMode::Adventure;
        entry.health.0 = STARTING_HEALTH; // Valence starts players at 14.
        entry
            .attributes
            .set_base_value(EntityAttribute::GenericAttackSpeed, 1024.0);
        commands.entity(entry.entity).insert((
            Player::default(),
            valence::equipment::EquipmentInventorySync,
        ));
        commands::advertise(&mut entry.client);
        entry.client.send_chat_message(
            "Welcome to Skyforge. Choose a Bed Wars mode at a lobby guide or use /play.",
        );
    }
}

fn tick_matches(
    mut commands: Commands,
    server: Res<Server>,
    layers: Res<Layers>,
    mut matches: ResMut<Matches>,
    mut clients: RoundPlayers,
    mut chunks: Query<&mut ChunkLayer>,
    drops: Query<
        (
            Entity,
            &shop::Drop,
            &Position,
            &mut valence::entity::item::Stack,
        ),
        Without<Despawned>,
    >,
) {
    let tick = server.current_tick();
    for (_, mut entry) in &mut clients {
        match entry.player.life {
            Life::Arriving(arrival) if tick >= arrival => arrive_in_lobby(&mut entry),
            Life::Lobby if entry.position.0.y < VOID_HEIGHT => teleport(&mut entry, LOBBY),
            _ => {}
        }
    }

    let development = matches.development;
    for mode in Mode::ALL {
        let round = matches.round_mut(mode);
        let layer = layers.arenas[mode.index()];
        round.queue.retain(|entity| clients.contains(*entity));
        match round.phase {
            Phase::Waiting => {
                let required = if development { 2 } else { mode.capacity() };
                if round.queue.len() < required {
                    if round.countdown.take().is_some() {
                        tell_queue(
                            round,
                            &mut clients,
                            "Countdown cancelled. Waiting for players.",
                        );
                    }
                    continue;
                }
                let Some(deadline) = round.countdown else {
                    round.countdown = Some(tick + START_DELAY);
                    tell_queue(round, &mut clients, "Match starts in 10 seconds.");
                    continue;
                };
                if tick < deadline {
                    let left = deadline - tick;
                    if left <= 100 && left % 20 == 0 {
                        for entity in &round.queue {
                            if let Ok((_, mut entry)) = clients.get_mut(*entity) {
                                let position = entry.position.0;
                                sounds::tell(&mut entry.client, position, sounds::COUNTDOWN);
                            }
                        }
                    }
                    continue;
                }
                for (index, entity) in round.queue.drain(..required).enumerate() {
                    let (_, mut entry) = clients.get_mut(entity).expect("queued player is online");
                    let team = index % mode.team_count();
                    let base = mode.base(team);
                    round.teams[team].bed = true;
                    entry.player.seat = Some(Seat { mode, team });
                    set_layer(&mut entry, layer);
                    entry.player.life = Life::Respawning(tick + 1);
                    entry.client.send_chat_message(format!(
                        "{} started. Team {}.",
                        mode.name(),
                        base.name()
                    ));
                }
                let mut chunk = chunks.get_mut(layer).expect("arena layer exists");
                for base in mode.bases().filter(|base| !round.teams[base.index].bed) {
                    for pos in base.bed() {
                        chunk.set_block(pos, BlockState::AIR);
                    }
                }
                round.countdown = None;
                round.phase = Phase::Playing { started: tick };
            }
            Phase::Playing { started } => {
                let mut teams_alive = [false; 8];
                for (entity, mut entry) in &mut clients {
                    let Some(seat) = entry.player.seat.filter(|seat| seat.mode == mode) else {
                        continue;
                    };
                    let base = mode.base(seat.team);
                    match entry.player.life {
                        Life::Alive => {
                            if entry.position.0.y < VOID_HEIGHT
                                || combat::fall_damage(&mut entry, tick)
                            {
                                defeat(&mut commands, entity, &mut entry, round, tick);
                            }
                        }
                        Life::Respawning(deadline) if tick >= deadline => {
                            spawn_player(&mut entry, base, tick);
                            let sound = if tick == started + 1 {
                                sounds::START
                            } else {
                                sounds::RESPAWN
                            };
                            sounds::tell(&mut entry.client, base.spawn().into(), sound);
                        }
                        Life::Respawning(deadline) if tick % 20 == 0 => {
                            entry.client.send_action_bar_message(format!(
                                "Respawning in {}s",
                                (deadline - tick + 19) / 20
                            ))
                        }
                        _ => {}
                    }
                    if matches!(entry.player.life, Life::Alive | Life::Respawning(_)) {
                        teams_alive[seat.team] = true;
                    }
                    if entry.player.life != Life::Alive && entry.position.0.y < VOID_HEIGHT {
                        teleport(&mut entry, base.spawn());
                    }
                }

                let elapsed = tick - started;
                shop::generators(
                    &mut commands,
                    mode,
                    layer,
                    round,
                    elapsed,
                    &teams_alive,
                    &drops,
                );
                let mut remaining = mode.bases().filter(|base| teams_alive[base.index]);
                let survivors = (remaining.next(), remaining.next());
                let winner = survivors.0.filter(|_| survivors.1.is_none());
                let result = match survivors {
                    (None, _) => Some("Draw. All teams were eliminated.".into()),
                    (Some(base), None) => Some(format!("Team {} wins!", base.name())),
                    _ if elapsed >= PLAY_TIMEOUT => Some("Draw. Time expired.".into()),
                    _ => None,
                };
                for (entity, mut entry) in &mut clients {
                    let Some(seat) = entry.player.seat.filter(|seat| seat.mode == mode) else {
                        continue;
                    };
                    if let Some(message) = &result {
                        *entry.mode = GameMode::Spectator;
                        commands.entity(entity).remove::<OpenInventory>();
                        entry.client.send_chat_message(message.clone());
                        let won = winner.is_some_and(|base| base.index == seat.team);
                        let sound = if won { sounds::WIN } else { sounds::LOSS };
                        let position = entry.position.0;
                        sounds::tell(&mut entry.client, position, sound);
                    } else {
                        commands::sidebar(&mut entry, mode, round, &teams_alive, elapsed);
                    }
                }
                if result.is_some() {
                    round.phase = Phase::Results {
                        reset_at: tick + RESET_DELAY,
                    };
                }
            }
            Phase::Results { reset_at } if tick >= reset_at => {
                let mut chunk = chunks.get_mut(layer).expect("arena layer exists");
                for pos in round.placed.drain() {
                    chunk.set_block(pos, BlockState::AIR);
                }
                for base in mode.bases() {
                    base.restore_bed(&mut chunk);
                }
                for (entity, drop, _, _) in &drops {
                    if drop.mode == mode {
                        commands.entity(entity).insert(Despawned);
                    }
                }
                round.teams = Default::default();
                round.phase = Phase::Waiting;
                for (entity, mut entry) in &mut clients {
                    if entry.player.seat.is_some_and(|seat| seat.mode == mode) {
                        return_to_lobby(&mut commands, entity, &mut entry, layers.lobby, tick);
                    }
                }
            }
            Phase::Results { .. } => {}
        }
    }
}

fn tell_queue(round: &Round, clients: &mut RoundPlayers, message: &str) {
    for entity in &round.queue {
        if let Ok((_, mut entry)) = clients.get_mut(*entity) {
            entry.client.send_chat_message(message.to_owned());
        }
    }
}

/// Moves a player to another world. Valence sends the respawn packet for this
/// after the teleports of the same tick, and a respawn puts the client at 0, 0
/// with an empty inventory. Set the position and items on the next tick.
fn set_layer(entry: &mut PlayerQueryItem, layer: Entity) {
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

fn teleport(entry: &mut PlayerQueryItem, position: [f64; 3]) {
    entry.position.set(position);
    entry.player.fall_peak = position[1];
    entry.client.set_velocity(Vec3::ZERO);
}

fn spawn_player(entry: &mut PlayerQueryItem, base: Base, tick: i64) {
    entry.player.life = Life::Alive;
    entry.player.health = STARTING_HEALTH;
    entry.player.protected_until = tick + 40;
    entry.player.hurt_until = tick;
    entry.player.last_damage = 0.0;
    entry.player.sprinting = false;
    entry.player.digging = None;
    combat::clear_block(entry);
    let [x, _, z] = base.spawn();
    entry.look.yaw = x.atan2(-z).to_degrees() as f32;
    entry.look.pitch = 0.0;
    *entry.mode = GameMode::Survival;
    teleport(entry, base.spawn());
    clear_inventory(entry);
    entry
        .inventory
        .set_slot(TOOL_SLOT, ItemStack::new(ItemKind::WoodenSword, 1, None));
    entry
        .inventory
        .set_slot(45, ItemStack::new(ItemKind::Shield, 1, None));
    entry.held.set_slot(TOOL_SLOT);
    send_health(&mut entry.client, STARTING_HEALTH);
}

fn return_to_lobby(
    commands: &mut Commands,
    entity: Entity,
    entry: &mut PlayerQueryItem,
    lobby: Entity,
    tick: i64,
) {
    commands.entity(entity).remove::<OpenInventory>();
    commands::clear_sidebar(entry);
    combat::clear_block(entry);
    *entry.player = Player {
        life: Life::Arriving(tick + 1),
        ..Player::default()
    };
    set_layer(entry, lobby);
}

fn arrive_in_lobby(entry: &mut PlayerQueryItem) {
    entry.player.life = Life::Lobby;
    clear_inventory(entry);
    *entry.mode = GameMode::Adventure;
    teleport(entry, LOBBY);
    send_health(&mut entry.client, STARTING_HEALTH);
}

fn clear_inventory(entry: &mut PlayerQueryItem) {
    for slot in 0..entry.inventory.slot_count() {
        entry.inventory.set_slot(slot, ItemStack::EMPTY);
    }
    entry.inventory.changed = u64::MAX; // Send all slots, whatever the client has.
    entry.cursor.0 = ItemStack::EMPTY;
}

fn send_health(client: &mut Client, health: f32) {
    client.write_packet(&HealthUpdateS2c {
        health,
        food: VarInt(20),
        food_saturation: 5.0,
    });
}

fn defeat(
    commands: &mut Commands,
    entity: Entity,
    entry: &mut PlayerQueryItem,
    round: &Round,
    tick: i64,
) {
    let seat = entry.player.seat.expect("defeated player is in a match");
    let base = seat.mode.base(seat.team);
    let respawns = round.teams[seat.team].bed;
    entry.player.life = if respawns {
        Life::Respawning(tick + RESPAWN_DELAY)
    } else {
        Life::Eliminated
    };
    entry.player.digging = None;
    combat::clear_block(entry);
    clear_inventory(entry);
    commands.entity(entity).remove::<OpenInventory>();
    *entry.mode = GameMode::Spectator;
    teleport(entry, base.spawn());
    send_health(&mut entry.client, STARTING_HEALTH);
    entry.client.send_chat_message(if respawns {
        "Respawning in 5 seconds."
    } else {
        "Final death. Your bed is gone."
    });
}

#[cfg(test)]
mod tests;
