use std::collections::HashMap;
use valence::protocol::decode::PacketFrame;

use anyhow::Result;
use valence::nbt;
use valence::prelude::*;
use valence::protocol::packets::play::*;
use valence::protocol::{ByteAngle, Decode, Encode, Packet, PacketEncoder, VarInt};

use super::{copy, inventory, write};

#[derive(Default)]
pub(super) struct Entities {
    visible: HashMap<i32, Entity>,
}

struct Entity {
    kind: EntityKind,
    position: DVec3,
    yaw: ByteAngle,
    pitch: ByteAngle,
    flags: u8,
    blocking: bool,
}

impl Entity {
    fn new(kind: EntityKind, position: DVec3, yaw: ByteAngle, pitch: ByteAngle) -> Self {
        Self {
            kind,
            position,
            yaw,
            pitch,
            flags: 0,
            blocking: false,
        }
    }

    fn teleport(&self, id: VarInt, ground: bool, encoder: &mut PacketEncoder) -> Result<()> {
        write(encoder, 0x18, |out| {
            id.encode(&mut *out)?;
            position(self.position, out)?;
            self.yaw.encode(&mut *out)?;
            self.pitch.encode(&mut *out)?;
            ground.encode(out)
        })
    }
}

impl Entities {
    pub fn position(&self, id: i32) -> Option<DVec3> {
        self.visible.get(&id).map(|entity| entity.position)
    }

    pub fn clientbound(&mut self, frame: PacketFrame, encoder: &mut PacketEncoder) -> Result<()> {
        match frame.id {
            PlayerListS2c::ID => {
                player_list(frame.decode::<PlayerListS2c<'_>>()?, 0x38, false, encoder)?
            }
            PlayerRemoveS2c::ID => {
                let packet = frame.decode::<PlayerRemoveS2c<'_>>()?;
                write(encoder, 0x38, |out| {
                    VarInt(4).encode(&mut *out)?;
                    packet.uuids.encode(out)
                })?;
            }
            PlayerSpawnS2c::ID => {
                let packet = frame.decode::<PlayerSpawnS2c>()?;
                self.visible.insert(
                    packet.entity_id.0,
                    Entity::new(
                        EntityKind::PLAYER,
                        packet.position,
                        packet.yaw,
                        packet.pitch,
                    ),
                );
                write(encoder, 0x0c, |out| {
                    packet.entity_id.encode(&mut *out)?;
                    packet.player_uuid.encode(&mut *out)?;
                    position(packet.position, out)?;
                    packet.yaw.encode(&mut *out)?;
                    packet.pitch.encode(&mut *out)?;
                    0i16.encode(&mut *out)?;
                    127u8.encode(out)
                })?;
            }
            EntitySpawnS2c::ID => {
                let packet = frame.decode::<EntitySpawnS2c>()?;
                let kind = EntityKind::new(packet.kind.0);
                if kind == EntityKind::VILLAGER {
                    self.visible.insert(
                        packet.entity_id.0,
                        Entity::new(kind, packet.position, packet.yaw, packet.pitch),
                    );
                    write(encoder, 0x0f, |out| {
                        packet.entity_id.encode(&mut *out)?;
                        120u8.encode(&mut *out)?; // Legacy villager entity type.
                        position(packet.position, out)?;
                        packet.yaw.encode(&mut *out)?;
                        packet.pitch.encode(&mut *out)?;
                        packet.head_yaw.encode(&mut *out)?;
                        packet.velocity.encode(&mut *out)?;
                        127u8.encode(out)
                    })?;
                } else if kind == EntityKind::ITEM {
                    self.visible.insert(
                        packet.entity_id.0,
                        Entity::new(kind, packet.position, packet.yaw, packet.pitch),
                    );
                    write(encoder, 0x0e, |out| {
                        packet.entity_id.encode(&mut *out)?;
                        2u8.encode(&mut *out)?; // Legacy item object type.
                        position(packet.position, out)?;
                        packet.pitch.encode(&mut *out)?;
                        packet.yaw.encode(&mut *out)?;
                        1i32.encode(&mut *out)?;
                        packet.velocity.encode(out)
                    })?;
                }
            }
            EntityTrackerUpdateS2c::ID => {
                let packet = frame.decode::<EntityTrackerUpdateS2c<'_>>()?;
                if let Some(entity) = self.visible.get_mut(&packet.entity_id.0) {
                    metadata(entity, packet, encoder)?;
                }
            }
            EntityEquipmentUpdateS2c::ID => {
                let packet = frame.decode::<EntityEquipmentUpdateS2c>()?;
                for entry in &packet.equipment {
                    let slot = match entry.slot {
                        0 => 0i16,
                        2..=5 => i16::from(entry.slot) - 1,
                        _ => continue,
                    };
                    write(encoder, 0x04, |out| {
                        packet.entity_id.encode(&mut *out)?;
                        slot.encode(&mut *out)?;
                        inventory::slot(&entry.item, out)
                    })?;
                }
            }
            MoveRelativeS2c::ID => {
                let packet = frame.decode::<MoveRelativeS2c>()?;
                if let Some(entity) = self.visible.get_mut(&packet.entity_id.0) {
                    entity.position += relative(packet.delta);
                    entity.teleport(packet.entity_id, packet.on_ground, encoder)?;
                }
            }
            RotateAndMoveRelativeS2c::ID => {
                let packet = frame.decode::<RotateAndMoveRelativeS2c>()?;
                if let Some(entity) = self.visible.get_mut(&packet.entity_id.0) {
                    entity.position += relative(packet.delta);
                    entity.yaw = packet.yaw;
                    entity.pitch = packet.pitch;
                    entity.teleport(packet.entity_id, packet.on_ground, encoder)?;
                }
            }
            RotateS2c::ID => {
                let packet = frame.decode::<RotateS2c>()?;
                if let Some(entity) = self.visible.get_mut(&packet.entity_id.0) {
                    entity.yaw = packet.yaw;
                    entity.pitch = packet.pitch;
                    copy(encoder, 0x16, &frame)?;
                }
            }
            EntityPositionS2c::ID => {
                let packet = frame.decode::<EntityPositionS2c>()?;
                if let Some(entity) = self.visible.get_mut(&packet.entity_id.0) {
                    entity.position = packet.position;
                    entity.yaw = packet.yaw;
                    entity.pitch = packet.pitch;
                    entity.teleport(packet.entity_id, packet.on_ground, encoder)?;
                }
            }
            EntitySetHeadYawS2c::ID => copy(encoder, 0x19, &frame)?,
            EntityVelocityUpdateS2c::ID => copy(encoder, 0x12, &frame)?,
            EntityAnimationS2c::ID => copy(encoder, 0x0b, &frame)?,
            EntityStatusS2c::ID => copy(encoder, 0x1a, &frame)?,
            EntityDamageS2c::ID => {
                let packet = frame.decode::<EntityDamageS2c>()?;
                write(encoder, 0x1a, |out| {
                    packet.entity_id.0.encode(&mut *out)?;
                    2u8.encode(out)
                })?;
            }
            EntitiesDestroyS2c::ID => {
                let packet = frame.decode::<EntitiesDestroyS2c<'_>>()?;
                for entity in packet.entity_ids.iter() {
                    self.visible.remove(&entity.0);
                }
                copy(encoder, 0x13, &frame)?;
            }
            _ => {}
        }
        Ok(())
    }
}

fn position(pos: DVec3, out: &mut Vec<u8>) -> Result<()> {
    for component in pos.to_array() {
        ((component * 32.0).floor() as i32).encode(&mut *out)?;
    }
    Ok(())
}

fn relative(delta: [i16; 3]) -> DVec3 {
    DVec3::from_array(delta.map(f64::from)) / 4096.0
}

fn metadata(
    entity: &mut Entity,
    packet: EntityTrackerUpdateS2c<'_>,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let mut data = packet.tracked_values.0;
    let mut mapped = Vec::new();
    let mut update_flags = false;
    while !data.is_empty() {
        let index = u8::decode(&mut data)?;
        if index == 255 {
            break;
        }
        match VarInt::decode(&mut data)?.0 {
            0 => {
                let value = u8::decode(&mut data)?;
                if index == 0 {
                    entity.flags = value & 0x2b;
                    update_flags = true;
                } else if index == 8 && entity.kind == EntityKind::PLAYER {
                    entity.blocking = value & 1 != 0;
                    update_flags = true;
                }
            }
            6 => {
                let value = Option::<Text>::decode(&mut data)?;
                if index == 2 && entity.kind == EntityKind::VILLAGER {
                    0x82u8.encode(&mut mapped)?; // String at index 2.
                    value
                        .map(|name| name.to_legacy_lossy())
                        .unwrap_or_default()
                        .encode(&mut mapped)?;
                }
            }
            7 => {
                let value = ItemStack::decode(&mut data)?;
                if index == 8 && entity.kind == EntityKind::ITEM {
                    0xaau8.encode(&mut mapped)?; // Item stack at index 10.
                    inventory::slot(&value, &mut mapped)?;
                }
            }
            8 => {
                let value = bool::decode(&mut data)?;
                if index == 3 && entity.kind == EntityKind::VILLAGER {
                    3u8.encode(&mut mapped)?;
                    u8::from(value).encode(&mut mapped)?;
                }
            }
            kind => {
                if !skip(kind, &mut data)? {
                    break;
                }
            }
        }
    }
    if update_flags {
        0u8.encode(&mut mapped)?;
        (entity.flags | if entity.blocking { 0x10 } else { 0 }).encode(&mut mapped)?;
    }
    if !mapped.is_empty() {
        write(encoder, 0x1c, |out| {
            packet.entity_id.encode(&mut *out)?;
            out.extend_from_slice(&mapped);
            127u8.encode(out)
        })?;
    }
    Ok(())
}

/// Steps over a 1.20.1 metadata value. Returns false for a type whose size is
/// unknown, after which the remaining fields cannot be read.
pub(in crate::net) fn skip(kind: i32, source: &mut &[u8]) -> Result<bool> {
    match kind {
        0 | 8 => {
            u8::decode(source)?;
        }
        3 => {
            f32::decode(source)?;
        }
        6 => {
            Option::<Text>::decode(source)?;
        }
        7 => {
            ItemStack::decode(source)?;
        }
        1 | 12 | 14 | 15 | 19 | 20 | 21 | 22 | 24 | 25 => {
            VarInt::decode(source)?;
        }
        2 => {
            valence::protocol::VarLong::decode(source)?;
        }
        4 => {
            <&str>::decode(source)?;
        }
        5 => {
            Text::decode(source)?;
        }
        9 => {
            Vec3::decode(source)?;
        }
        10 => {
            BlockPos::decode(source)?;
        }
        11 => {
            Option::<BlockPos>::decode(source)?;
        }
        13 => {
            Option::<Uuid>::decode(source)?;
        }
        16 => {
            nbt::Compound::decode(source)?;
        }
        18 => {
            for _ in 0..3 {
                VarInt::decode(source)?;
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Writes the player list as it was until 1.19.2. The last two of those
/// releases also expect a chat key, which Skyforge never sends.
pub(in crate::net) fn player_list(
    packet: PlayerListS2c<'_>,
    id: i32,
    chat_key: bool,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let actions = packet.actions;
    for (enabled, action) in [
        (actions.add_player(), 0),
        (!actions.add_player() && actions.update_game_mode(), 1),
        (!actions.add_player() && actions.update_latency(), 2),
        (!actions.add_player() && actions.update_display_name(), 3),
    ] {
        if !enabled {
            continue;
        }
        write(encoder, id, |out| {
            VarInt(action).encode(&mut *out)?;
            VarInt(packet.entries.len() as i32).encode(&mut *out)?;
            for entry in packet.entries.iter() {
                entry.player_uuid.encode(&mut *out)?;
                match action {
                    0 => {
                        entry.username.encode(&mut *out)?;
                        entry.properties.encode(&mut *out)?;
                        VarInt(entry.game_mode as i32).encode(&mut *out)?;
                        VarInt(entry.ping).encode(&mut *out)?;
                        entry.display_name.encode(&mut *out)?;
                        if chat_key {
                            false.encode(&mut *out)?;
                        }
                    }
                    1 => VarInt(entry.game_mode as i32).encode(&mut *out)?,
                    2 => VarInt(entry.ping).encode(&mut *out)?,
                    _ => entry.display_name.encode(&mut *out)?,
                }
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use valence::protocol::{PacketDecoder, RawBytes};

    #[test]
    fn sneaking_shows_when_the_pose_comes_first() {
        let mut entity = Entity::new(EntityKind::PLAYER, DVec3::ZERO, ByteAngle(0), ByteAngle(0));
        let mut encoder = PacketEncoder::new();
        let packet = EntityTrackerUpdateS2c {
            entity_id: VarInt(7),
            tracked_values: RawBytes(&[6, 20, 5, 0, 0, 2, 255]),
        };
        metadata(&mut entity, packet, &mut encoder).unwrap();
        let mut decoder = PacketDecoder::new();
        decoder.queue_bytes(encoder.take());
        let frame = decoder.try_next_packet().unwrap().unwrap();
        assert_eq!(frame.id, 0x1c);
        assert_eq!(&frame.body[..], [7, 0, 2, 127]);
    }
}
