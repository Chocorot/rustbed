use valence::event_loop::PacketEvent;
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::{
    BlockUpdateS2c, DamageTiltS2c, EntityDamageS2c, PlayerActionC2s, PlayerInteractItemC2s,
    UpdateSelectedSlotC2s,
};

use super::*;

const HURT_WINDOW: i64 = 10;
const ATTACK_REACH: f64 = 3.2;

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
        if offset.length_squared() > ATTACK_REACH.powi(2) || !offset.is_finite() {
            continue;
        }
        let Ok(chunk) = chunks.get(attacker.layer.0) else {
            continue;
        };
        let eye = attacker.position.0 + DVec3::Y * 1.45;
        if !unobstructed(chunk, eye, eye + offset, None) {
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
            hits.push((event.entity, defending.mode, packet));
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
    for (victim, mode, packet) in hits {
        for (entity, mut entry) in &mut clients {
            if entity != victim && entry.player.seat.is_some_and(|seat| seat.mode == mode) {
                entry.client.write_packet(&packet);
            }
        }
    }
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
        let point = (start + offset * (f64::from(step) / f64::from(samples)))
            .floor()
            .as_ivec3();
        let block = BlockPos::new(point.x, point.y, point.z);
        Some(block) == target_block
            || chunk
                .block(block)
                .is_some_and(|block| block.state == BlockState::AIR)
    })
}

fn in_reach(position: DVec3, block: BlockPos) -> bool {
    (position + DVec3::Y * 1.5).distance_squared(arena::center(block)) <= 5.25_f64.powi(2)
}

pub(super) fn place_blocks(
    mut matches: ResMut<Matches>,
    mut events: EventReader<valence::interact_block::InteractBlockEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut layers: Query<&mut ChunkLayer>,
) {
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let Some(seat) = entry.player.alive() else {
            continue;
        };
        let round = matches.round_mut(seat.mode);
        if event.hand != Hand::Main || !matches!(round.phase, Phase::Playing { .. }) {
            continue;
        }
        let Ok(mut layer) = layers.get_mut(entry.layer.0) else {
            continue;
        };
        let (team_wool, wool_block) = seat.mode.base(seat.team).wool();
        let slot = entry.held.slot();
        let stack = entry.inventory.slot(slot);
        let block = match stack.item {
            item if item == team_wool => wool_block,
            ItemKind::Terracotta => BlockState::TERRACOTTA,
            ItemKind::OakPlanks => BlockState::OAK_PLANKS,
            ItemKind::Obsidian => BlockState::OBSIDIAN,
            _ => continue,
        };

        let pos = event.position.get_in_direction(event.face);
        let Some(current) = layer.block(pos).map(|block| block.state) else {
            continue;
        };
        let occupied = entry.position.0.distance_squared(arena::center(pos)) < 0.8
            || (entry.position.0 + DVec3::Y).distance_squared(arena::center(pos)) < 0.8;
        let shop_or_forge = seat.mode.bases().any(|base| {
            [base.shop(false), base.shop(true), base.forge()]
                .iter()
                .any(|site| pos == *site || pos == site.get_in_direction(Direction::Up))
        });
        if !arena::buildable(pos)
            || !in_reach(entry.position.0, pos)
            || occupied
            || shop_or_forge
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
        if layer.set_block(pos, block).is_some() {
            round.placed.insert(pos);
            let remaining = stack.count - 1;
            if remaining == 0 {
                entry.inventory.set_slot(slot, ItemStack::EMPTY);
            } else {
                entry.inventory.set_slot_amount(slot, remaining);
            }
        }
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
        let Some(state) = layer.block(pos).map(|block| block.state) else {
            continue;
        };
        match event.state {
            DiggingState::Start => {
                entry.player.digging = in_reach(entry.position.0, pos).then_some((pos, tick));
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
            && in_reach(entry.position.0, pos)
            && unobstructed(
                &layer,
                entry.position.0 + DVec3::Y * 1.45,
                arena::center(pos),
                Some(pos),
            )
        {
            if round.placed.remove(&pos) {
                layer.set_block(pos, BlockState::AIR);
                continue;
            }
            if let Some(base) = enemy_bed {
                round.teams[base.index].bed = false;
                for bed_pos in base.bed() {
                    layer.set_block(bed_pos, BlockState::AIR);
                }
                messages.push((seat.mode, format!("Team {} lost its bed!", base.name())));
                continue;
            }
        }
        entry.client.write_packet(&BlockUpdateS2c {
            position: pos,
            block_id: state,
        });
    }
    for (mode, message) in messages {
        for mut entry in &mut clients {
            if entry.player.seat.is_some_and(|seat| seat.mode == mode) {
                entry.client.send_chat_message(message.clone());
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
        BlockState::TERRACOTTA if pickaxe => 6,
        BlockState::TERRACOTTA => 55,
        BlockState::OAK_PLANKS => 55,
        _ if item == ItemKind::Shears => 3,
        _ => 11,
    }
}
