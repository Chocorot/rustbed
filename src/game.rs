use std::collections::HashSet;

use valence::entity::EntityStatuses;
use valence::event_loop::PacketEvent;
use valence::interact_block::InteractBlockEvent;
use valence::inventory::HeldItem;
use valence::prelude::bevy_ecs::query::QueryData;
use valence::prelude::*;
use valence::protocol::packets::play::{BlockUpdateS2c, CommandExecutionC2s, HealthUpdateS2c};
use valence::protocol::{VarInt, WritePacket};

use crate::arena::{self, Team, LOBBY};

pub const MAX_PLAYERS: usize = 8;
const MIN_PLAYERS: usize = 2;
const START_DELAY: i64 = 200;
const RESET_DELAY: i64 = 120;
const PLAY_TIMEOUT: i64 = 20 * 60 * 25;
const STARTING_HEALTH: f32 = 20.0;
const TOOL_SLOT: u16 = 36;
const WOOL_PER_PURCHASE: i8 = 16;

mod commands;

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Round>()
            .add_systems(Startup, arena::setup)
            .add_systems(
                Update,
                (
                    despawn_disconnected_clients,
                    join_players,
                    shop,
                    place_blocks,
                    dig,
                    fight,
                    tick_round,
                )
                    .chain(),
            );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Lobby { starts_at: Option<i64> },
    Playing { ends_at: i64 },
    Results { resets_at: i64 },
}

#[derive(Resource)]
struct Round {
    phase: Phase,
    beds: [bool; 2],
    placed_blocks: HashSet<BlockPos>,
}

impl Default for Round {
    fn default() -> Self {
        Self {
            phase: Phase::Lobby { starts_at: None },
            beds: [true; 2],
            placed_blocks: HashSet::new(),
        }
    }
}

#[derive(Component)]
struct Player {
    team: Option<Team>,
    alive: bool,
    health: f32,
    coins: u16,
    next_attack: i64,
    protected_until: i64,
    digging: Option<BlockPos>,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            team: None,
            alive: false,
            health: STARTING_HEALTH,
            coins: 0,
            next_attack: 0,
            protected_until: 0,
            digging: None,
        }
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
    held: &'static HeldItem,
    look: &'static mut Look,
    statuses: &'static mut EntityStatuses,
}

#[derive(QueryData)]
#[query_data(mutable)]
struct JoiningClient {
    entity: Entity,
    client: &'static mut Client,
    entity_layer: &'static mut EntityLayerId,
    visible_chunks: &'static mut VisibleChunkLayer,
    visible_entities: &'static mut VisibleEntityLayers,
    position: &'static mut Position,
    mode: &'static mut GameMode,
}

fn join_players(
    mut commands: Commands,
    mut clients: Query<JoiningClient, Added<Client>>,
    layers: Query<Entity, With<ChunkLayer>>,
) {
    let layer = layers.single();
    for mut entry in &mut clients {
        entry.entity_layer.0 = layer;
        entry.visible_chunks.0 = layer;
        entry.visible_entities.0.insert(layer);
        entry.position.set(LOBBY);
        *entry.mode = GameMode::Adventure;
        commands.entity(entry.entity).insert(Player::default());
        commands::advertise(&mut entry.client);
        entry.client.send_chat_message(
            "Welcome to Skyforge. Rounds start with at least two players. Type /shop for prices.",
        );
    }
}

fn tick_round(
    server: Res<Server>,
    mut round: ResMut<Round>,
    mut clients: Query<(Entity, PlayerQuery), Without<Despawned>>,
    mut layers: Query<&mut ChunkLayer>,
) {
    let tick = server.current_tick();
    match round.phase {
        Phase::Lobby { starts_at } => {
            for (_, mut entry) in &mut clients {
                if entry.position.0.y < 80.0 {
                    entry.position.set(LOBBY);
                    entry.client.set_velocity(Vec3::ZERO);
                }
            }
            let count = clients.iter().count();
            if count < MIN_PLAYERS {
                if starts_at.is_some() {
                    round.phase = Phase::Lobby { starts_at: None };
                    for (_, mut entry) in &mut clients {
                        entry
                            .client
                            .send_chat_message("Countdown cancelled. Waiting for more players.");
                    }
                }
                return;
            }
            let Some(deadline) = starts_at else {
                round.phase = Phase::Lobby {
                    starts_at: Some(tick + START_DELAY),
                };
                for (_, mut entry) in &mut clients {
                    entry
                        .client
                        .send_chat_message("The round starts in 10 seconds.");
                }
                return;
            };
            if tick < deadline {
                return;
            }

            let mut roster: Vec<_> = clients.iter().map(|(entity, _)| entity).collect();
            roster.sort_unstable();
            for (index, entity) in roster.into_iter().enumerate() {
                let (_, mut entry) = clients.get_mut(entity).expect("listed player is present");
                let team = Team::ALL[index % Team::ALL.len()];
                entry.player.team = Some(team);
                spawn_player(&mut entry, team, tick);
                entry
                    .client
                    .send_chat_message(format!("Round started. You are on Team {}.", team.name()));
            }
            round.phase = Phase::Playing {
                ends_at: tick + PLAY_TIMEOUT,
            };
        }
        Phase::Playing { ends_at } => {
            let mut alive = [false; 2];
            for (_, mut entry) in &mut clients {
                let Some(team) = entry.player.team.filter(|_| entry.player.alive) else {
                    if *entry.mode != GameMode::Spectator && entry.position.0.y < 80.0 {
                        entry.position.set(LOBBY);
                    }
                    continue;
                };
                if entry.position.0.y < 50.0 {
                    defeat(&mut entry, team, &round, tick);
                }
                if !entry.player.alive {
                    continue;
                }
                alive[team.index()] = true;
                if tick % 20 == 0 {
                    if near_shop(entry.position.0, team, 1.5) {
                        entry.player.coins = entry.player.coins.saturating_add(1);
                    }
                    entry.client.send_action_bar_message(format!(
                        "{} | {} coins | Your bed: {}",
                        team.name(),
                        entry.player.coins,
                        if round.beds[team.index()] {
                            "intact"
                        } else {
                            "destroyed"
                        },
                    ));
                }
            }
            let result = match alive {
                [true, false] => "Amber wins!",
                [false, true] => "Violet wins!",
                [false, false] => "Draw. Both teams were eliminated.",
                [true, true] if tick >= ends_at => "Draw. Time expired.",
                [true, true] => return,
            };
            for (_, mut entry) in &mut clients {
                *entry.mode = GameMode::Adventure;
                entry.client.send_chat_message(result);
            }
            round.phase = Phase::Results {
                resets_at: tick + RESET_DELAY,
            };
        }
        Phase::Results { resets_at } if tick >= resets_at => {
            let mut layer = layers.single_mut();
            for pos in round.placed_blocks.drain() {
                layer.set_block(pos, BlockState::AIR);
            }
            for team in Team::ALL {
                team.restore_bed(&mut layer);
            }
            *round = Round::default();
            for (_, mut entry) in &mut clients {
                *entry.player = Player::default();
                clear_inventory(&mut entry);
                *entry.mode = GameMode::Adventure;
                entry.position.set(LOBBY);
                entry.client.set_velocity(Vec3::ZERO);
                send_health(&mut entry.client, STARTING_HEALTH);
                entry
                    .client
                    .send_chat_message("Arena reset. You are back in the lobby.");
            }
        }
        Phase::Results { .. } => {}
    }
}

fn spawn_player(entry: &mut PlayerQueryItem, team: Team, tick: i64) {
    entry.player.alive = true;
    entry.player.health = STARTING_HEALTH;
    entry.player.next_attack = tick;
    entry.player.protected_until = tick + 40;
    entry.player.digging = None;
    entry.position.set(team.spawn());
    entry.look.yaw = if team == Team::Amber { -90.0 } else { 90.0 };
    entry.look.pitch = 0.0;
    *entry.mode = GameMode::Survival;
    clear_inventory(entry);
    entry
        .inventory
        .set_slot(TOOL_SLOT, ItemStack::new(ItemKind::WoodenSword, 1, None));
    entry.inventory.set_slot(
        TOOL_SLOT + 1,
        ItemStack::new(team.wool().0, WOOL_PER_PURCHASE, None),
    );
    entry.client.set_velocity(Vec3::ZERO);
    send_health(&mut entry.client, STARTING_HEALTH);
}

fn clear_inventory(entry: &mut PlayerQueryItem) {
    for slot in 0..entry.inventory.slot_count() {
        entry.inventory.set_slot(slot, ItemStack::EMPTY);
    }
    entry.cursor.0 = ItemStack::EMPTY;
}

fn send_health(client: &mut Client, health: f32) {
    client.write_packet(&HealthUpdateS2c {
        health,
        food: VarInt(20),
        food_saturation: 5.0,
    });
}

fn defeat(entry: &mut PlayerQueryItem, team: Team, round: &Round, tick: i64) {
    if round.beds[team.index()] {
        spawn_player(entry, team, tick);
        entry
            .client
            .send_chat_message("You respawned at your base.");
    } else {
        entry.player.alive = false;
        entry.player.digging = None;
        clear_inventory(entry);
        *entry.mode = GameMode::Spectator;
        entry.position.set(team.spawn());
        entry.client.set_velocity(Vec3::ZERO);
        send_health(&mut entry.client, STARTING_HEALTH);
        entry
            .client
            .send_chat_message("Your bed is gone. You are out for this round.");
    }
}

fn near_shop(position: DVec3, team: Team, distance: f64) -> bool {
    position.distance_squared(arena::center(team.shop()) + DVec3::Y * 0.5) <= distance * distance
}

fn shop(
    round: Res<Round>,
    mut events: EventReader<PacketEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let Some(packet) = event.decode::<CommandExecutionC2s>() else {
            continue;
        };
        let message = packet.command.0.trim();
        if message == "shop" {
            entry.client.send_chat_message("Shop: /buy wool (4 coins for 16) | /buy sword (8 coins). Use your base's gold block.");
            continue;
        }
        let Some(item) = message.strip_prefix("buy ") else {
            continue;
        };
        let Some(team) = entry.player.team.filter(|_| entry.player.alive) else {
            continue;
        };
        if !matches!(round.phase, Phase::Playing { .. }) {
            continue;
        }
        if !near_shop(entry.position.0, team, 3.0) {
            entry
                .client
                .send_chat_message("Move closer to your base's gold block.");
            continue;
        }

        let (cost, kind, amount) = match item {
            "wool" => (4, team.wool().0, WOOL_PER_PURCHASE),
            "sword" => (8, ItemKind::StoneSword, 1),
            _ => {
                entry
                    .client
                    .send_chat_message("Unknown item. Type /shop for the available items.");
                continue;
            }
        };
        if entry.player.coins < cost {
            entry
                .client
                .send_chat_message(format!("You need {cost} coins."));
            continue;
        }

        let slot = if kind == ItemKind::StoneSword {
            let existing = (9..=45).find(|&slot| entry.inventory.slot(slot).item == kind);
            if existing.is_some() {
                entry
                    .client
                    .send_chat_message("You already have a stone sword.");
                continue;
            }
            (9..=45).find(|&slot| entry.inventory.slot(slot).item == ItemKind::WoodenSword)
        } else {
            (9..=44).rev().find(|&slot| {
                let stack = entry.inventory.slot(slot);
                stack.item == kind && stack.count <= 64 - amount
            })
        };
        let slot = slot.or_else(|| {
            (9..=44)
                .rev()
                .find(|&slot| entry.inventory.slot(slot).is_empty())
        });
        let Some(slot) = slot else {
            entry
                .client
                .send_chat_message("Make room in your inventory first.");
            continue;
        };
        let stack = entry.inventory.slot(slot);
        let new_count = if stack.item == kind {
            stack.count + amount
        } else {
            amount
        };
        entry
            .inventory
            .set_slot(slot, ItemStack::new(kind, new_count, None));
        entry.player.coins -= cost;
        entry.client.send_chat_message(format!(
            "Bought {item}. {} coins remaining.",
            entry.player.coins
        ));
    }
}

fn in_reach(position: DVec3, block: BlockPos) -> bool {
    (position + DVec3::Y * 1.5).distance_squared(arena::center(block)) <= 5.5 * 5.5
}

fn place_blocks(
    mut round: ResMut<Round>,
    mut events: EventReader<InteractBlockEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut layers: Query<&mut ChunkLayer>,
) {
    let mut layer = layers.single_mut();
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let Some(team) = entry.player.team.filter(|_| entry.player.alive) else {
            continue;
        };
        if event.hand != Hand::Main || !matches!(round.phase, Phase::Playing { .. }) {
            continue;
        }
        let (item, state) = team.wool();
        let slot = entry.held.slot();
        let stack = entry.inventory.slot(slot);
        if stack.item != item || stack.is_empty() {
            continue;
        }

        let pos = event.position.get_in_direction(event.face);
        let current = layer
            .block(pos)
            .map_or(BlockState::AIR, |block| block.state);
        let occupied = entry.position.0.distance_squared(arena::center(pos)) < 0.8
            || (entry.position.0 + DVec3::Y).distance_squared(arena::center(pos)) < 0.8;
        if !arena::buildable(pos)
            || !in_reach(entry.position.0, pos)
            || occupied
            || current != BlockState::AIR
            || layer
                .block(event.position)
                .is_none_or(|block| block.state == BlockState::AIR)
        {
            entry.client.write_packet(&BlockUpdateS2c {
                position: pos,
                block_id: current,
            });
            continue;
        }
        if layer.set_block(pos, state).is_some() {
            round.placed_blocks.insert(pos);
            let remaining = stack.count - 1;
            if remaining == 0 {
                entry.inventory.set_slot(slot, ItemStack::EMPTY);
            } else {
                entry.inventory.set_slot_amount(slot, remaining);
            }
        }
    }
}

fn dig(
    mut round: ResMut<Round>,
    mut events: EventReader<DiggingEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut layers: Query<&mut ChunkLayer>,
) {
    let mut layer = layers.single_mut();
    let mut announcements = Vec::new();
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let Some(team) = entry.player.team.filter(|_| entry.player.alive) else {
            continue;
        };
        if !matches!(round.phase, Phase::Playing { .. }) {
            continue;
        }
        match event.state {
            DiggingState::Start => {
                entry.player.digging =
                    in_reach(entry.position.0, event.position).then_some(event.position);
                continue;
            }
            DiggingState::Abort => {
                entry.player.digging = None;
                continue;
            }
            DiggingState::Stop => {}
        }

        if entry.player.digging.take() == Some(event.position)
            && in_reach(entry.position.0, event.position)
        {
            if round.placed_blocks.remove(&event.position) {
                layer.set_block(event.position, BlockState::AIR);
                continue;
            }
            if let Some(enemy) = Team::ALL.into_iter().find(|other| {
                *other != team && round.beds[other.index()] && other.bed().contains(&event.position)
            }) {
                round.beds[enemy.index()] = false;
                for pos in enemy.bed() {
                    layer.set_block(pos, BlockState::AIR);
                }
                announcements.push(format!("Team {} lost its bed!", enemy.name()));
                continue;
            }
        }
        if let Some(block) = layer.block(event.position) {
            entry.client.write_packet(&BlockUpdateS2c {
                position: event.position,
                block_id: block.state,
            });
        }
    }
    for announcement in announcements {
        for mut entry in &mut clients {
            entry.client.send_chat_message(announcement.clone());
        }
    }
}

fn fight(
    server: Res<Server>,
    round: Res<Round>,
    mut events: EventReader<InteractEntityEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    let tick = server.current_tick();
    for event in events.read() {
        if event.interact != EntityInteraction::Attack
            || !matches!(round.phase, Phase::Playing { .. })
        {
            continue;
        }
        let Ok([mut attacker, mut victim]) = clients.get_many_mut([event.client, event.entity])
        else {
            continue;
        };
        let Some(team) = victim.player.team.filter(|_| victim.player.alive) else {
            continue;
        };
        if !attacker.player.alive
            || attacker.player.team == Some(team)
            || tick < attacker.player.next_attack
            || tick < victim.player.protected_until
        {
            continue;
        }
        let offset = victim.position.0 - attacker.position.0;
        if !offset.is_finite() || offset.length_squared() > 3.4 * 3.4 {
            continue;
        }
        attacker.player.next_attack = tick + 12;
        victim.player.protected_until = tick + 8;
        let damage = match attacker.inventory.slot(attacker.held.slot()).item {
            ItemKind::StoneSword => 6.0,
            ItemKind::WoodenSword => 4.0,
            _ => 1.0,
        };
        victim.player.health -= damage;
        if victim.player.health <= 0.0 {
            defeat(&mut victim, team, &round, tick);
        } else {
            send_health(&mut victim.client, victim.player.health);
            let direction = DVec3::new(offset.x, 0.0, offset.z).normalize_or_zero();
            victim
                .client
                .set_velocity([direction.x as f32 * 7.0, 5.0, direction.z as f32 * 7.0]);
            victim.statuses.trigger(EntityStatus::PlayAttackSound);
            victim.client.trigger_status(EntityStatus::PlayAttackSound);
        }
    }
}

#[cfg(test)]
mod tests;
