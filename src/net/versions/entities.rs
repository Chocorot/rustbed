use std::collections::HashMap;

use anyhow::Result;
use valence::prelude::*;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::*;
use valence::protocol::{Decode, Encode, Packet, PacketEncoder, VarInt, Velocity};

use super::super::legacy::entities::{player_list as old_player_list, skip};
use super::table::*;
use super::tables::Out;
use super::{copy, items};

const PLAYER: usize = 0;
const VILLAGER: usize = 1;
const ITEM: usize = 2;
// Before 1.14, objects such as dropped items had their own short list of kinds,
// and before 1.13 mobs were numbered by hand too.
const OLD_VILLAGER: i32 = 120;
const OLD_ITEM: u8 = 2;

/// The number of the client's own player. Valence calls it 0, which clients from
/// 26.2 on take for an entity without a number yet, and crash. Valence counts the
/// other entities up from 1, so they stay clear of this one.
pub(super) fn own(table: &Table) -> i32 {
    if table.protocol < V26_2 {
        0
    } else {
        i32::MAX
    }
}

/// Puts that number into a packet about one entity, which starts with its ID.
fn renumber(table: &Table, frame: &mut PacketFrame) -> Result<()> {
    let mut rest = &frame.body[..];
    let mut body = Vec::new();
    match frame.id {
        EntitiesDestroyS2c::ID | PlayerListS2c::ID | PlayerRemoveS2c::ID => return Ok(()),
        EntityStatusS2c::ID if i32::decode(&mut rest)? == 0 => own(table).encode(&mut body)?,
        EntityStatusS2c::ID => return Ok(()),
        // Packets that Skyforge leaves out also come by, and may be empty.
        _ if VarInt::decode(&mut rest).is_ok_and(|id| id.0 == 0) => {
            VarInt(own(table)).encode(&mut body)?
        }
        _ => return Ok(()),
    }
    body.extend_from_slice(rest);
    frame.body = body.as_slice().into();
    Ok(())
}

/// The kinds of the entities this client can see. Metadata fields only have a
/// meaning together with the kind of entity they belong to.
pub(super) struct Entities {
    table: &'static Table,
    kinds: HashMap<i32, EntityKind>,
}

impl Entities {
    pub fn new(table: &'static Table) -> Self {
        Self {
            table,
            kinds: HashMap::new(),
        }
    }

    pub fn join(&mut self) {
        self.kinds.insert(own(self.table), EntityKind::PLAYER);
    }

    pub fn packet(&mut self, mut frame: PacketFrame, encoder: &mut PacketEncoder) -> Result<()> {
        let table = self.table;
        if own(table) != 0 {
            renumber(table, &mut frame)?;
        }
        match frame.id {
            PlayerSpawnS2c::ID => {
                let p = frame.decode::<PlayerSpawnS2c>()?;
                self.kinds.insert(p.entity_id.0, EntityKind::PLAYER);
                spawn_player(table, p, encoder)?;
            }
            EntitySpawnS2c::ID => {
                let p = frame.decode::<EntitySpawnS2c>()?;
                let kind = EntityKind::new(p.kind.0);
                match kind {
                    EntityKind::VILLAGER if table.protocol < V1_19 => spawn_mob(table, p, encoder)?,
                    EntityKind::VILLAGER => spawn(table, VILLAGER, p, encoder)?,
                    EntityKind::ITEM => spawn(table, ITEM, p, encoder)?,
                    _ => return Ok(()),
                }
                self.kinds.insert(p.entity_id.0, kind);
            }
            EntityTrackerUpdateS2c::ID => {
                let p = frame.decode::<EntityTrackerUpdateS2c<'_>>()?;
                if let Some(kind) = self.kinds.get(&p.entity_id.0) {
                    metadata(table, *kind, p, encoder)?;
                }
            }
            EntityEquipmentUpdateS2c::ID => {
                equipment(table, frame.decode::<EntityEquipmentUpdateS2c>()?, encoder)?
            }
            MoveRelativeS2c::ID if table.protocol < V26_3 => {
                copy(table, encoder, Out::Move, &frame)?
            }
            MoveRelativeS2c::ID => {
                let p = frame.decode::<MoveRelativeS2c>()?;
                table.write(encoder, Out::Move, |out| {
                    p.entity_id.encode(&mut *out)?;
                    VarInt(i32::from(p.on_ground)).encode(&mut *out)?;
                    p.delta.encode(out)
                })?;
            }
            RotateAndMoveRelativeS2c::ID if table.protocol < V26_3 => {
                copy(table, encoder, Out::MoveLook, &frame)?
            }
            RotateAndMoveRelativeS2c::ID => {
                let p = frame.decode::<RotateAndMoveRelativeS2c>()?;
                table.write(encoder, Out::MoveLook, |out| {
                    p.entity_id.encode(&mut *out)?;
                    VarInt(i32::from(p.on_ground)).encode(&mut *out)?;
                    p.delta.encode(&mut *out)?;
                    p.yaw.encode(&mut *out)?;
                    p.pitch.encode(out)
                })?;
            }
            RotateS2c::ID if table.protocol < V26_3 => copy(table, encoder, Out::Look, &frame)?,
            RotateS2c::ID => {
                let p = frame.decode::<RotateS2c>()?;
                table.write(encoder, Out::Look, |out| {
                    p.entity_id.encode(&mut *out)?;
                    p.on_ground.encode(&mut *out)?;
                    p.yaw.encode(&mut *out)?;
                    p.pitch.encode(out)
                })?;
            }
            EntitySetHeadYawS2c::ID => copy(table, encoder, Out::HeadYaw, &frame)?,
            EntityStatusS2c::ID => copy(table, encoder, Out::Status, &frame)?,
            ItemPickupAnimationS2c::ID => {
                let p = frame.decode::<ItemPickupAnimationS2c>()?;
                table.write(encoder, Out::Collect, |out| {
                    p.collected_entity_id.encode(&mut *out)?;
                    match p.collector_entity_id {
                        VarInt(0) => VarInt(own(table)).encode(&mut *out)?,
                        other => other.encode(&mut *out)?,
                    }
                    if table.protocol >= V1_11 {
                        p.pickup_item_count.encode(out)?;
                    }
                    Ok(())
                })?;
            }
            EntityAnimationS2c::ID if table.protocol < V26_3 => {
                copy(table, encoder, Out::Animation, &frame)?
            }
            EntityAnimationS2c::ID => {
                animation(table, frame.decode::<EntityAnimationS2c>()?, encoder)?
            }
            EntitiesDestroyS2c::ID => {
                let p = frame.decode::<EntitiesDestroyS2c<'_>>()?;
                for id in p.entity_ids.iter() {
                    self.kinds.remove(&id.0);
                    // 1.17 alone removes entities one at a time.
                    if table.protocol == V1_17 {
                        table.write(encoder, Out::Destroy, |out| id.encode(out))?;
                    }
                }
                if table.protocol != V1_17 {
                    copy(table, encoder, Out::Destroy, &frame)?;
                }
            }
            EntityPositionS2c::ID if table.protocol < V1_21_2 => {
                copy(table, encoder, Out::Teleport, &frame)?
            }
            EntityPositionS2c::ID => {
                let p = frame.decode::<EntityPositionS2c>()?;
                table.write(encoder, Out::PositionSync, |out| {
                    p.entity_id.encode(&mut *out)?;
                    if table.protocol >= V26_3 {
                        VarInt(0).encode(&mut *out)?; // Linear path.
                    }
                    p.position.encode(&mut *out)?;
                    if table.protocol < V26_3 {
                        DVec3::ZERO.encode(&mut *out)?; // Movement.
                    }
                    p.yaw.to_degrees().encode(&mut *out)?;
                    p.pitch.to_degrees().encode(&mut *out)?;
                    if table.protocol >= V26_4 {
                        p.yaw.to_degrees().encode(&mut *out)?; // Head.
                    }
                    p.on_ground.encode(out)
                })?;
            }
            EntityVelocityUpdateS2c::ID if table.protocol < V1_21_9 => {
                copy(table, encoder, Out::Velocity, &frame)?
            }
            EntityVelocityUpdateS2c::ID => {
                let p = frame.decode::<EntityVelocityUpdateS2c>()?;
                table.write(encoder, Out::Velocity, |out| {
                    p.entity_id.encode(&mut *out)?;
                    velocity(p.velocity, out)
                })?;
            }
            EntityDamageS2c::ID => {
                let p = frame.decode::<EntityDamageS2c>()?;
                if table.protocol < V1_19_4 {
                    return table.write(encoder, Out::Status, |out| {
                        p.entity_id.0.encode(&mut *out)?;
                        2u8.encode(out) // Hurt.
                    });
                }
                table.write(encoder, Out::Damage, |out| {
                    p.entity_id.encode(&mut *out)?;
                    VarInt(table.player_attack).encode(&mut *out)?;
                    p.source_cause_id.encode(&mut *out)?;
                    p.source_direct_id.encode(&mut *out)?;
                    p.source_pos.encode(out)
                })?;
            }
            EntityAttributesS2c::ID => {
                attributes(table, frame.decode::<EntityAttributesS2c<'_>>()?, encoder)?
            }
            PlayerListS2c::ID => {
                let p = frame.decode::<PlayerListS2c<'_>>()?;
                if table.protocol < V1_19_3 {
                    let id = table.clientbound(Out::PlayerInfo)?;
                    old_player_list(p, id, table.protocol >= V1_19, encoder)?;
                } else {
                    player_list(table, p, encoder)?;
                }
            }
            PlayerRemoveS2c::ID if table.protocol < V1_19_3 => {
                let p = frame.decode::<PlayerRemoveS2c<'_>>()?;
                table.write(encoder, Out::PlayerInfo, |out| {
                    VarInt(4).encode(&mut *out)?;
                    p.uuids.encode(out)
                })?;
            }
            PlayerRemoveS2c::ID => copy(table, encoder, Out::PlayerRemove, &frame)?,
            _ => {}
        }
        Ok(())
    }
}

fn spawn_player(table: &Table, p: PlayerSpawnS2c, encoder: &mut PacketEncoder) -> Result<()> {
    if table.protocol >= V1_20_2 {
        let entity = EntitySpawnS2c {
            entity_id: p.entity_id,
            object_uuid: p.player_uuid,
            kind: VarInt(0),
            position: p.position,
            pitch: p.pitch,
            yaw: p.yaw,
            head_yaw: p.yaw,
            data: VarInt(0),
            velocity: Velocity([0; 3]),
        };
        return spawn(table, PLAYER, entity, encoder);
    }
    table.write(encoder, Out::SpawnPlayer, |out| {
        p.entity_id.encode(&mut *out)?;
        p.player_uuid.encode(&mut *out)?;
        p.position.encode(&mut *out)?;
        p.yaw.encode(&mut *out)?;
        p.pitch.encode(&mut *out)?;
        if table.protocol < V1_15 {
            255u8.encode(out)?; // The metadata follows in its own packet.
        }
        Ok(())
    })
}

fn spawn_mob(table: &Table, p: EntitySpawnS2c, encoder: &mut PacketEncoder) -> Result<()> {
    table.write(encoder, Out::SpawnMob, |out| {
        p.entity_id.encode(&mut *out)?;
        p.object_uuid.encode(&mut *out)?;
        if table.protocol < V1_11 {
            (OLD_VILLAGER as u8).encode(&mut *out)?;
        } else if table.protocol < V1_13 {
            VarInt(OLD_VILLAGER).encode(&mut *out)?;
        } else {
            VarInt(table.entities[VILLAGER]).encode(&mut *out)?;
        }
        p.position.encode(&mut *out)?;
        p.yaw.encode(&mut *out)?;
        p.pitch.encode(&mut *out)?;
        p.head_yaw.encode(&mut *out)?;
        p.velocity.encode(&mut *out)?;
        if table.protocol < V1_15 {
            255u8.encode(out)?; // The metadata follows in its own packet.
        }
        Ok(())
    })
}

fn spawn(table: &Table, kind: usize, p: EntitySpawnS2c, encoder: &mut PacketEncoder) -> Result<()> {
    table.write(encoder, Out::SpawnEntity, |out| {
        p.entity_id.encode(&mut *out)?;
        p.object_uuid.encode(&mut *out)?;
        if table.protocol < V1_14 {
            OLD_ITEM.encode(&mut *out)?;
        } else {
            VarInt(table.entities[kind]).encode(&mut *out)?;
        }
        p.position.encode(&mut *out)?;
        if table.protocol >= V1_21_9 {
            velocity(p.velocity, out)?;
        }
        p.pitch.encode(&mut *out)?;
        p.yaw.encode(&mut *out)?;
        if table.protocol >= V1_19 {
            p.head_yaw.encode(&mut *out)?;
            p.data.encode(&mut *out)?;
        } else {
            1i32.encode(&mut *out)?; // The velocity below counts.
        }
        if table.protocol < V1_21_9 {
            p.velocity.encode(out)?;
        }
        Ok(())
    })
}

fn equipment(
    table: &Table,
    p: EntityEquipmentUpdateS2c,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    if table.protocol < V1_16 {
        for entry in &p.equipment {
            table.write(encoder, Out::Equipment, |out| {
                p.entity_id.encode(&mut *out)?;
                VarInt(entry.slot.into()).encode(&mut *out)?;
                items::stack(table, &entry.item, out)
            })?;
        }
        return Ok(());
    }
    table.write(encoder, Out::Equipment, |out| {
        p.entity_id.encode(&mut *out)?;
        for (index, entry) in p.equipment.iter().enumerate() {
            let more = index + 1 < p.equipment.len();
            (entry.slot as u8 | u8::from(more) << 7).encode(&mut *out)?;
            items::stack(table, &entry.item, out)?;
        }
        Ok(())
    })
}

fn attributes(
    table: &Table,
    p: EntityAttributesS2c<'_>,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let Some(speed) = p
        .properties
        .iter()
        .find(|property| property.key.as_str() == "minecraft:generic.attack_speed")
    else {
        return Ok(());
    };
    table.write(encoder, Out::Attributes, |out| {
        p.entity_id.encode(&mut *out)?;
        if table.protocol < V1_17 {
            1i32.encode(&mut *out)?;
        } else {
            VarInt(1).encode(&mut *out)?;
        }
        if table.protocol < V1_16 {
            "generic.attackSpeed".encode(&mut *out)?;
        } else if table.protocol < V1_20_5 {
            "minecraft:generic.attack_speed".encode(&mut *out)?;
        } else {
            VarInt(table.attack_speed).encode(&mut *out)?;
        }
        speed.value.encode(&mut *out)?;
        VarInt(0).encode(out) // No modifiers.
    })
}

fn velocity(velocity: Velocity, out: &mut Vec<u8>) -> Result<()> {
    let components = velocity.0.map(|component| f64::from(component) / 8000.0);
    let magnitude = components
        .iter()
        .fold(0.0f64, |max, value| max.max(value.abs()));
    if magnitude == 0.0 {
        return 0u8.encode(out);
    }
    let scale = magnitude.ceil() as u64;
    let extended = scale > 3;
    let mut packed = (scale & 3) | (u64::from(extended) << 2);
    for (index, component) in components.into_iter().enumerate() {
        let scaled = ((component / scale as f64 + 1.0) * 16383.0).round() as u64;
        packed |= scaled << (3 + index * 15);
    }
    out.extend_from_slice(&(packed as u16).to_le_bytes());
    ((packed >> 16) as u32).encode(&mut *out)?;
    if extended {
        VarInt((scale >> 2) as i32).encode(out)?;
    }
    Ok(())
}

pub(super) fn skip_lp_vector(data: &mut &[u8]) -> Result<()> {
    let first = u8::decode(data)?;
    if first == 0 {
        return Ok(());
    }
    u8::decode(data)?;
    u32::decode(data)?;
    if first & 4 != 0 {
        VarInt::decode(data)?;
    }
    Ok(())
}

fn animation(table: &Table, p: EntityAnimationS2c, encoder: &mut PacketEncoder) -> Result<()> {
    let action = match p.animation {
        0 | 3 => {
            return table.write(encoder, Out::Swing, |out| {
                p.entity_id.encode(&mut *out)?;
                VarInt(i32::from(p.animation == 3)).encode(&mut *out)?;
                VarInt(1).encode(&mut *out)?; // The usual "whack" swing.
                VarInt(6).encode(out) // Ticks.
            });
        }
        2 => 0u8, // Wake up.
        4 => 1,   // Critical hit.
        5 => 2,   // Enchanted critical hit.
        _ => return Ok(()),
    };
    table.write(encoder, Out::Animation, |out| {
        p.entity_id.encode(&mut *out)?;
        action.encode(out)
    })
}

/// The numbers a release gives to the metadata fields and types in use.
struct Fields {
    /// Index of the first field that belongs to a living entity or an item.
    first: u8,
    skin: u8,
    arm: u8,
    arm_type: i32,
    float: i32,
    name: i32,
    slot: i32,
    boolean: i32,
    pose: i32,
}

impl Fields {
    fn new(table: &Table) -> Self {
        let protocol = table.protocol;
        // Gravity took a field in 1.10, the pose in 1.14, and freezing in 1.17.
        // Living entities gained one for bee stings in 1.15.
        let (first, skin) = match protocol {
            ..V1_10 => (5, 12),
            V1_10..V1_14 => (6, 13),
            V1_14..V1_15 => (7, 15),
            V1_15..V1_17 => (7, 16),
            V1_17..V1_21_9 => (8, 17),
            _ => (8, 16),
        };
        let (float, name, slot, boolean) = match protocol {
            ..V1_13 => (2, 3, 5, 6),
            V1_13..V1_19_3 => (2, 5, 6, 7),
            _ => (3, 6, 7, 8),
        };
        Self {
            first,
            skin,
            arm: if protocol < V1_21_9 { skin + 1 } else { 15 },
            arm_type: match protocol {
                ..V1_21_11 => 0,
                V1_21_11 => 38,
                _ => 42,
            },
            float,
            name,
            slot,
            boolean,
            pose: match protocol {
                ..V1_19_3 => 18,
                V1_19_3 => 19,
                V1_19_4..V1_20_5 => 20,
                V1_20_5..V1_21_9 => 21,
                _ => 20,
            },
        }
    }
}

/// Translates the metadata Skyforge relies on and leaves out the rest, since
/// field numbers and types differ between releases.
fn metadata(
    table: &Table,
    entity: EntityKind,
    p: EntityTrackerUpdateS2c<'_>,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let fields = Fields::new(table);
    let mut source = p.tracked_values.0;
    let mut data = Vec::new();
    let living = entity != EntityKind::ITEM;
    let player = entity == EntityKind::PLAYER;
    while !source.is_empty() {
        let index = u8::decode(&mut source)?;
        if index == 255 {
            break;
        }
        let kind = VarInt::decode(&mut source)?.0;
        let mut value = Vec::new();
        // Matches the 1.20.1 field and gives this release's field and type.
        let field = match kind {
            0 => {
                u8::decode(&mut source)?.encode(&mut value)?;
                match index {
                    0 => Some((0, 0)),
                    8 if living => Some((fields.first, 0)),
                    17 if player => Some((fields.skin, 0)),
                    18 if player => Some((fields.arm, fields.arm_type)),
                    _ => None,
                }
            }
            3 => {
                f32::decode(&mut source)?.encode(&mut value)?;
                (index == 9 && living).then_some((fields.first + 1, fields.float))
            }
            6 => {
                let content = Option::<Text>::decode(&mut source)?;
                if table.protocol < V1_13 {
                    let plain = content.map(|name| name.to_legacy_lossy());
                    plain.unwrap_or_default().encode(&mut value)?;
                } else {
                    content.is_some().encode(&mut value)?;
                    if let Some(content) = content {
                        table.text(&content, &mut value)?;
                    }
                }
                (index == 2).then_some((2, fields.name))
            }
            7 => {
                items::stack(table, &ItemStack::decode(&mut source)?, &mut value)?;
                (index == 8 && !living).then_some((fields.first, fields.slot))
            }
            8 => {
                bool::decode(&mut source)?.encode(&mut value)?;
                let last = if table.protocol < V1_10 { 4 } else { 5 };
                (3..=last)
                    .contains(&index)
                    .then_some((index, fields.boolean))
            }
            20 => {
                VarInt::decode(&mut source)?.encode(&mut value)?;
                (index == 6 && table.protocol >= V1_14).then_some((6, fields.pose))
            }
            _ => {
                if !skip(kind, &mut source)? {
                    break;
                }
                None
            }
        };
        if let Some((index, kind)) = field {
            index.encode(&mut data)?;
            VarInt(kind).encode(&mut data)?;
            data.extend_from_slice(&value);
        }
    }
    if !data.is_empty() {
        table.write(encoder, Out::Metadata, |out| {
            p.entity_id.encode(&mut *out)?;
            out.extend_from_slice(&data);
            255u8.encode(out)
        })?;
    }
    Ok(())
}

fn player_list(table: &Table, p: PlayerListS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    table.write(encoder, Out::PlayerInfo, |out| {
        let flags = [
            p.actions.add_player(),
            p.actions.initialize_chat(),
            p.actions.update_game_mode(),
            p.actions.update_listed(),
            p.actions.update_latency(),
            p.actions.update_display_name(),
        ]
        .into_iter()
        .enumerate()
        .fold(0u8, |flags, (bit, enabled)| {
            flags | (u8::from(enabled) << bit)
        });
        flags.encode(&mut *out)?;
        VarInt(p.entries.len() as i32).encode(&mut *out)?;
        for player in p.entries.iter() {
            player.player_uuid.encode(&mut *out)?;
            if p.actions.add_player() {
                player.username.encode(&mut *out)?;
                player.properties.encode(&mut *out)?;
            }
            if p.actions.initialize_chat() {
                player.chat_data.encode(&mut *out)?;
            }
            if p.actions.update_game_mode() {
                VarInt(player.game_mode as i32).encode(&mut *out)?;
            }
            if p.actions.update_listed() {
                player.listed.encode(&mut *out)?;
            }
            if p.actions.update_latency() {
                VarInt(player.ping).encode(&mut *out)?;
            }
            if p.actions.update_display_name() {
                player.display_name.is_some().encode(&mut *out)?;
                if let Some(value) = &player.display_name {
                    table.text(value, out)?;
                }
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use valence::protocol::{PacketDecoder, RawBytes};

    fn translated(kind: EntityKind, fields: &[u8]) -> Option<Vec<u8>> {
        let mut encoder = PacketEncoder::new();
        let packet = EntityTrackerUpdateS2c {
            entity_id: VarInt(7),
            tracked_values: RawBytes(fields),
        };
        let table = Table::newest();
        metadata(table, kind, packet, &mut encoder).unwrap();
        let mut decoder = PacketDecoder::new();
        decoder.queue_bytes(encoder.take());
        let frame = decoder.try_next_packet().unwrap()?;
        assert_eq!(frame.id, table.clientbound(Out::Metadata).unwrap());
        Some(frame.body.to_vec())
    }

    #[test]
    fn player_metadata_moves_to_its_new_fields() {
        // Skin parts, absorption (dropped), main hand and the sneaking pose.
        let old = [17, 0, 0x7f, 15, 3, 0, 0, 0, 0, 18, 0, 1, 6, 20, 5, 255];
        assert_eq!(
            translated(EntityKind::PLAYER, &old).unwrap(),
            [7, 16, 0, 0x7f, 15, 42, 1, 6, 20, 5, 255]
        );
    }

    #[test]
    fn fields_after_an_unsupported_one_are_kept() {
        let old = [18, 18, 2, 0, 1, 3, 8, 1, 255];
        assert_eq!(
            translated(EntityKind::VILLAGER, &old).unwrap(),
            [7, 3, 8, 1, 255]
        );
        assert!(translated(EntityKind::ITEM, &[8, 0, 1, 255]).is_none());
    }

    #[test]
    fn velocity_round_trips_through_its_packed_form() {
        let mut out = Vec::new();
        velocity(Velocity([0; 3]), &mut out).unwrap();
        assert_eq!(out, [0]);

        for sent in [[4000i16, -8000, 1], [32000, 0, -32000]] {
            out.clear();
            velocity(Velocity(sent), &mut out).unwrap();
            let low = u64::from(u16::from_le_bytes([out[0], out[1]]));
            let high = u64::from(u32::from_be_bytes([out[2], out[3], out[4], out[5]]));
            let packed = low | high << 16;
            let mut rest = &out[6..];
            let mut scale = packed & 3;
            if packed & 4 != 0 {
                scale |= (VarInt::decode(&mut rest).unwrap().0 as u64) << 2;
            }
            assert!(rest.is_empty());
            for (index, component) in sent.into_iter().enumerate() {
                let raw = (packed >> (3 + index * 15) & 0x7fff) as f64;
                let value = (raw * 2.0 / 32766.0 - 1.0) * scale as f64;
                assert!((value - f64::from(component) / 8000.0).abs() < 0.001);
            }
            let mut data = out.as_slice();
            skip_lp_vector(&mut data).unwrap();
            assert!(data.is_empty());
        }
    }
}
