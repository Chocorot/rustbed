use valence::event_loop::PacketEvent;
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::{
    BlockUpdateS2c, DamageTiltS2c, EntityDamageS2c, PlayerActionC2s, PlayerInteractItemC2s,
    UpdateSelectedSlotC2s,
};
use valence::protocol::sound::{Sound, SoundCategory};

use super::sounds::Noise;
use super::*;

const HURT_WINDOW: i64 = 10;
// Clients reach three blocks from the eye. The rest allows for movement that has
// not arrived yet.
const ATTACK_REACH: f64 = 3.5;
/// The reach that the vanilla server allows, for the same reason.
const BLOCK_REACH: f64 = 6.0;
const BED_HEIGHT: f64 = 0.5625;

pub(super) fn sword_damage(item: ItemKind) -> f32 {
    match item {
        ItemKind::WoodenSword => 5.0,
        ItemKind::StoneSword => 6.0,
        ItemKind::IronSword => 7.0,
        _ => 1.0,
    }
}

pub(super) fn is_sword(item: ItemKind) -> bool {
    sword_damage(item) > 1.0
}

pub(super) fn inputs(
    matches: Res<Matches>,
    mut packets: EventReader<PacketEvent>,
    mut sprint: EventReader<SprintEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    for event in sprint.read() {
        if let Ok(mut entry) = clients.get_mut(event.client) {
            entry.player.sprinting = event.state == SprintState::Start;
        }
    }
    for event in packets.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        if let Some(use_item) = event.decode::<PlayerInteractItemC2s>() {
            if entry
                .player
                .alive()
                .is_some_and(|seat| matches!(matches.round(seat.mode).phase, Phase::Playing { .. }))
                && is_sword(entry.inventory.slot(entry.held.slot()).item)
                && (use_item.hand == Hand::Main
                    || entry.inventory.slot(45).item == ItemKind::Shield)
            {
                entry.player.block_slot = Some(entry.held.slot());
                entry.flags.set_using_item(true);
                entry.flags.set_off_hand_active(use_item.hand == Hand::Off);
            }
        } else if event.decode::<UpdateSelectedSlotC2s>().is_some()
            || event
                .decode::<PlayerActionC2s>()
                .is_some_and(|packet| packet.action == PlayerAction::ReleaseUseItem)
        {
            clear_block(&mut entry);
        }
    }
}

pub(super) fn clear_block(entry: &mut PlayerQueryItem) {
    entry.player.block_slot = None;
    entry.flags.set_using_item(false);
}

pub(super) fn fall_damage(entry: &mut PlayerQueryItem, tick: i64) -> bool {
    let y = entry.position.0.y;
    if !entry.ground.0 {
        entry.player.fall_peak = entry.player.fall_peak.max(y);
        return false;
    }
    let damage = (entry.player.fall_peak - y - 3.0).ceil() as f32;
    entry.player.fall_peak = y;
    if damage <= 0.0 || tick < entry.player.protected_until {
        return false;
    }
    apply_damage(entry, damage, tick).is_some() && entry.player.health <= 0.0
}

fn apply_damage(entry: &mut PlayerQueryItem, damage: f32, tick: i64) -> Option<bool> {
    if tick < entry.player.hurt_until {
        let extra = damage - entry.player.last_damage;
        if extra <= 0.0 {
            return None;
        }
        entry.player.last_damage = damage;
        entry.player.health -= extra;
        if entry.player.health > 0.0 {
            send_health(&mut entry.client, entry.player.health);
        }
        return Some(false);
    }
    entry.player.hurt_until = tick + HURT_WINDOW;
    entry.player.last_damage = damage;
    entry.player.health -= damage;
    if entry.player.health > 0.0 {
        send_health(&mut entry.client, entry.player.health);
    }
    Some(true)
}

pub(super) fn fight(
    mut commands: Commands,
    server: Res<Server>,
    matches: Res<Matches>,
    chunks: Query<&ChunkLayer>,
    registries: Res<valence::registry::RegistryCodec>,
    mut events: EventReader<InteractEntityEvent>,
    mut clients: Query<(Entity, PlayerQuery), Without<Despawned>>,
) {
    let tick = server.current_tick();
    let mut hits = Vec::new();
    for event in events.read() {
        if event.interact != EntityInteraction::Attack {
            continue;
        }
        let Ok([(_, mut attacker), (_, mut victim)]) =
            clients.get_many_mut([event.client, event.entity])
        else {
            continue;
        };
        let (Some(attacking), Some(defending)) = (attacker.player.alive(), victim.player.alive())
        else {
            continue;
        };
        if attacking.mode != defending.mode
            || attacking.team == defending.team
            || tick < victim.player.protected_until
        {
            continue;
        }
        let round = matches.round(attacking.mode);
        if !matches!(round.phase, Phase::Playing { .. }) {
            continue;
        }
        let offset = victim.position.0 - attacker.position.0;
        if !offset.is_finite() {
            continue;
        }
        let eye = eye(attacker.position.0, attacker.entity_flags.sneaking());
        let (min, max) = body(victim.position.0, victim.entity_flags.sneaking());
        let nearest = eye.clamp(min, max);
        if eye.distance_squared(nearest) > ATTACK_REACH.powi(2) {
            continue;
        }
        let Ok(chunk) = chunks.get(attacker.layer.0) else {
            continue;
        };
        let middle = (min + max) * 0.5;
        let visible = [nearest, middle, middle.with_y(min.y), middle.with_y(max.y)]
            .iter()
            .any(|&point| unobstructed(chunk, eye, point, None));
        if !visible {
            continue;
        }

        let item = attacker.inventory.slot(attacker.held.slot()).item;
        let mut damage = sword_damage(item);
        if !attacker.ground.0
            && !attacker.player.sprinting
            && attacker.player.fall_peak - attacker.position.0.y > 0.05
        {
            damage *= 1.5;
        }
        if is_sword(item) && round.teams[attacking.team].sharpness {
            damage += 1.25;
        }
        if victim.player.block_slot == Some(victim.held.slot())
            && is_sword(victim.inventory.slot(victim.held.slot()).item)
        {
            damage = (damage + 1.0) * 0.5;
        }
        let Some(knockback) = apply_damage(&mut victim, damage, tick) else {
            continue;
        };
        if victim.player.health <= 0.0 {
            defeat(&mut commands, event.entity, &mut victim, round, tick);
            let position = attacker.position.0;
            sounds::tell(&mut attacker.client, position, sounds::KILL);
        } else if knockback {
            let source = VarInt(attacker.entity_id.get() + 1);
            let source_type_id = registries
                .registry(ident!("damage_type"))
                .iter()
                .position(|kind| kind.name.as_str() == "minecraft:player_attack")
                .expect("player attack damage type exists");
            let packet = EntityDamageS2c {
                entity_id: VarInt(victim.entity_id.get()),
                source_type_id: VarInt(source_type_id as i32),
                source_cause_id: source,
                source_direct_id: source,
                source_pos: None,
            };
            victim.client.write_packet(&EntityDamageS2c {
                entity_id: VarInt(0),
                ..packet
            });
            victim.client.write_packet(&DamageTiltS2c {
                entity_id: VarInt(0),
                yaw: offset.z.atan2(offset.x).to_degrees() as f32 - victim.look.yaw,
            });
            hits.push((event.entity, defending.mode, packet, victim.position.0));
            let direction = DVec3::new(offset.x, 0.0, offset.z)
                .normalize_or_zero()
                .as_vec3();
            let horizontal = if attacker.player.sprinting { 10.0 } else { 6.0 };
            victim
                .client
                .set_velocity(direction * horizontal + Vec3::Y * 6.0);
            attacker.player.sprinting = false;
        }
    }
    for (victim, mode, packet, position) in hits {
        for (entity, mut entry) in &mut clients {
            if entity != victim && entry.player.seat.is_some_and(|seat| seat.mode == mode) {
                entry.client.write_packet(&packet);
                entry.client.play_sound(
                    Sound::EntityPlayerHurt,
                    SoundCategory::Player,
                    position,
                    1.0,
                    1.0,
                );
            }
        }
    }
}

/// Releases disagree on the height of a sneaking player's eyes: 1.27 from 1.14
/// and 1.54 before. This is in between.
fn eye(position: DVec3, sneaking: bool) -> DVec3 {
    position + DVec3::Y * if sneaking { 1.4 } else { 1.62 }
}

/// The lowest and highest corner of the space that a player takes up.
fn body(position: DVec3, sneaking: bool) -> (DVec3, DVec3) {
    let height = if sneaking { 1.5 } else { 1.8 };
    (
        position - DVec3::new(0.3, 0.0, 0.3),
        position + DVec3::new(0.3, height, 0.3),
    )
}

fn is_bed(state: BlockState) -> bool {
    state.to_kind() == BlockKind::RedBed
}

fn unobstructed(
    chunk: &ChunkLayer,
    start: DVec3,
    target: DVec3,
    target_block: Option<BlockPos>,
) -> bool {
    let offset = target - start;
    let samples = (offset.length() * 8.0).ceil() as i32;
    (1..samples).all(|step| {
        let point = start + offset * (f64::from(step) / f64::from(samples));
        let cell = point.floor().as_ivec3();
        let block = BlockPos::new(cell.x, cell.y, cell.z);
        Some(block) == target_block
            || chunk.block(block).is_some_and(|block| {
                block.state == BlockState::AIR
                    || is_bed(block.state) && point.y - point.y.floor() > BED_HEIGHT
            })
    })
}

/// Whether any part of a block can be seen. Players often aim at a corner.
fn visible(chunk: &ChunkLayer, eye: DVec3, pos: BlockPos, state: BlockState) -> bool {
    const PARTS: [f64; 3] = [0.05, 0.5, 0.95];
    let height = if is_bed(state) { BED_HEIGHT } else { 1.0 };
    let corner = arena::feet(pos) - DVec3::new(0.5, 0.0, 0.5);
    PARTS.iter().any(|&x| {
        PARTS.iter().any(|&y| {
            PARTS.iter().any(|&z| {
                let part = corner + DVec3::new(x, y * height, z);
                unobstructed(chunk, eye, part, Some(pos))
            })
        })
    })
}

fn in_reach(eye: DVec3, block: BlockPos) -> bool {
    eye.distance_squared(arena::center(block)) <= BLOCK_REACH.powi(2)
}

fn placed_block(item: ItemKind) -> Option<BlockState> {
    match item {
        ItemKind::Terracotta => Some(BlockState::TERRACOTTA),
        ItemKind::OakPlanks => Some(BlockState::OAK_PLANKS),
        ItemKind::Obsidian => Some(BlockState::OBSIDIAN),
        // Solo has a base for every color.
        _ => Mode::Solo
            .bases()
            .map(Base::wool)
            .find_map(|(wool, block)| (wool == item).then_some(block)),
    }
}

/// Undoes a placement that the client has already shown: it removed the item
/// from the stack and put the block in the world.
fn refuse(entry: &mut PlayerQueryItem, slot: u16, blocks: &[(BlockPos, BlockState)]) {
    entry.inventory.changed |= 1 << slot;
    for &(position, block_id) in blocks {
        entry
            .client
            .write_packet(&BlockUpdateS2c { position, block_id });
    }
}

/// Runs for every packet, so that the held item and the position are those the
/// player had when placing.
pub(super) fn place_blocks(
    mut matches: ResMut<Matches>,
    mut events: EventReader<valence::interact_block::InteractBlockEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut layers: Query<&mut ChunkLayer>,
) {
    if events.is_empty() {
        return;
    }
    let players: Vec<_> = clients
        .iter()
        .filter(|entry| entry.player.life == Life::Alive)
        .map(|entry| {
            let (min, max) = body(entry.position.0, entry.entity_flags.sneaking());
            // Clients do not report very small movements.
            (entry.layer.0, min + 0.03, max - 0.03)
        })
        .collect();
    let mut noises = Vec::new();
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let slot = if event.hand == Hand::Main {
            entry.held.slot()
        } else {
            45
        };
        let stack = entry.inventory.slot(slot);
        let Some(block) = placed_block(stack.item).filter(|_| !stack.is_empty()) else {
            continue;
        };
        let remaining = stack.count - 1;
        let Ok(mut layer) = layers.get_mut(entry.layer.0) else {
            continue;
        };
        let pos = event.position.get_in_direction(event.face);
        let current = [event.position, pos]
            .map(|pos| (pos, layer.block(pos).map_or(BlockState::AIR, |b| b.state)));
        let [(_, against), (_, replaced)] = current;

        let allowed = entry.player.alive().filter(|seat| {
            let corner = arena::feet(pos) - DVec3::new(0.5, 0.0, 0.5);
            let occupied = players.iter().any(|&(world, min, max)| {
                world == entry.layer.0
                    && min.cmplt(corner + DVec3::ONE).all()
                    && max.cmpgt(corner).all()
            });
            let shop_or_forge = seat.mode.bases().any(|base| {
                [base.shop(false), base.shop(true), base.forge()]
                    .iter()
                    .any(|site| pos == *site || pos == site.get_in_direction(Direction::Up))
            });
            let eye = eye(entry.position.0, entry.entity_flags.sneaking());
            matches!(matches.round(seat.mode).phase, Phase::Playing { .. })
                && arena::buildable(pos)
                && in_reach(eye, pos)
                && !occupied
                && !shop_or_forge
                && replaced == BlockState::AIR
                && against != BlockState::AIR
        });
        let Some(seat) = allowed.filter(|_| layer.set_block(pos, block).is_some()) else {
            refuse(&mut entry, slot, &current);
            continue;
        };
        matches.round_mut(seat.mode).placed.insert(pos);
        if remaining == 0 {
            entry.inventory.set_slot(slot, ItemStack::EMPTY);
        } else {
            entry.inventory.set_slot_amount(slot, remaining);
        }
        noises.push((*entry.entity_id, seat.mode, Noise::Placed(pos, block)));
    }
    for (maker, mode, noise) in noises {
        sounds::others(&mut clients, maker, mode, &noise);
    }
}

pub(super) fn dig(
    server: Res<Server>,
    mut matches: ResMut<Matches>,
    mut events: EventReader<DiggingEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut layers: Query<&mut ChunkLayer>,
) {
    let tick = server.current_tick();
    let mut messages = Vec::new();
    let mut noises = Vec::new();
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let Some(seat) = entry.player.alive() else {
            continue;
        };
        let round = matches.round_mut(seat.mode);
        if !matches!(round.phase, Phase::Playing { .. }) {
            continue;
        }
        let Ok(mut layer) = layers.get_mut(entry.layer.0) else {
            continue;
        };
        let pos = event.position;
        let eye = eye(entry.position.0, entry.entity_flags.sneaking());
        let Some(state) = layer.block(pos).map(|block| block.state) else {
            continue;
        };
        match event.state {
            DiggingState::Start => {
                entry.player.digging = in_reach(eye, pos).then_some((pos, tick));
                continue;
            }
            DiggingState::Abort => {
                entry.player.digging = None;
                continue;
            }
            DiggingState::Stop => {}
        }

        let enemy_bed = seat.mode.bases().find(|base| {
            base.index != seat.team && round.teams[base.index].bed && base.bed().contains(&pos)
        });
        let item = entry.inventory.slot(entry.held.slot()).item;
        let min_ticks = if enemy_bed.is_some() {
            4
        } else {
            mining_ticks(state, item)
        };
        if entry
            .player
            .digging
            .take()
            .is_some_and(|(started_pos, started)| started_pos == pos && tick - started >= min_ticks)
            && in_reach(eye, pos)
            && visible(&layer, eye, pos, state)
        {
            if round.placed.remove(&pos) {
                layer.set_block(pos, BlockState::AIR);
                noises.push((*entry.entity_id, seat.mode, Noise::Broken(pos, state)));
                continue;
            }
            if let Some(base) = enemy_bed {
                round.teams[base.index].bed = false;
                for bed_pos in base.bed() {
                    layer.set_block(bed_pos, BlockState::AIR);
                }
                noises.push((*entry.entity_id, seat.mode, Noise::Broken(pos, state)));
                messages.push((seat.mode, format!("Team {} lost its bed!", base.name())));
                continue;
            }
        }
        // Clients remove both halves of a bed.
        let bed = seat.mode.bases().map(Base::bed);
        let bed = bed.into_iter().find(|bed| bed.contains(&pos));
        for position in bed.unwrap_or([pos, pos]) {
            if let Some(block) = layer.block(position) {
                entry.client.write_packet(&BlockUpdateS2c {
                    position,
                    block_id: block.state,
                });
            }
        }
    }
    for (maker, mode, noise) in noises {
        sounds::others(&mut clients, maker, mode, &noise);
    }
    for (mode, message) in messages {
        for mut entry in &mut clients {
            if entry.player.seat.is_some_and(|seat| seat.mode == mode) {
                entry.client.send_chat_message(message.clone());
                let position = entry.position.0;
                sounds::tell(&mut entry.client, position, sounds::BED);
            }
        }
    }
}

fn mining_ticks(state: BlockState, item: ItemKind) -> i64 {
    let diamond = item == ItemKind::DiamondPickaxe;
    let pickaxe = diamond || item == ItemKind::WoodenPickaxe;
    match state {
        BlockState::OBSIDIAN if diamond => 180,
        BlockState::OBSIDIAN => 4_900,
        BlockState::TERRACOTTA if diamond => 3,
        BlockState::TERRACOTTA if pickaxe => 6,
        BlockState::TERRACOTTA => 55,
        BlockState::OAK_PLANKS => 55,
        _ if item == ItemKind::Shears => 3,
        _ => 11,
    }
}
