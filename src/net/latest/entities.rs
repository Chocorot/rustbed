use std::collections::HashMap;

use anyhow::Result;
use valence::prelude::*;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::*;
use valence::protocol::{Decode, Encode, Packet, PacketEncoder, VarInt, Velocity};

use super::super::{legacy::entities::skip, write};
use super::{copy, ids::play_out, items, text};

const PLAYER: i32 = 161;
const VILLAGER: i32 = 145;
const ITEM: i32 = 74;

/// The kinds of the entities this client can see. Metadata fields only have a
/// meaning together with the kind of entity they belong to.
#[derive(Default)]
pub(super) struct Entities {
    kinds: HashMap<i32, EntityKind>,
}

impl Entities {
    pub fn join(&mut self, own: i32) {
        self.kinds.insert(own, EntityKind::PLAYER);
    }

    pub fn packet(&mut self, frame: PacketFrame, encoder: &mut PacketEncoder) -> Result<()> {
        match frame.id {
            PlayerSpawnS2c::ID => {
                let p = frame.decode::<PlayerSpawnS2c>()?;
                self.kinds.insert(p.entity_id.0, EntityKind::PLAYER);
                spawn(
                    encoder,
                    PLAYER,
                    EntitySpawnS2c {
                        entity_id: p.entity_id,
                        object_uuid: p.player_uuid,
                        kind: VarInt(PLAYER),
                        position: p.position,
                        pitch: p.pitch,
                        yaw: p.yaw,
                        head_yaw: p.yaw,
                        data: VarInt(0),
                        velocity: Velocity([0; 3]),
                    },
                )?;
            }
            EntitySpawnS2c::ID => {
                let p = frame.decode::<EntitySpawnS2c>()?;
                let entity = EntityKind::new(p.kind.0);
                let kind = match entity {
                    EntityKind::VILLAGER => VILLAGER,
                    EntityKind::ITEM => ITEM,
                    _ => return Ok(()),
                };
                self.kinds.insert(p.entity_id.0, entity);
                spawn(encoder, kind, p)?;
            }
            EntityTrackerUpdateS2c::ID => {
                let p = frame.decode::<EntityTrackerUpdateS2c<'_>>()?;
                if let Some(kind) = self.kinds.get(&p.entity_id.0) {
                    metadata(*kind, p, encoder)?;
                }
            }
            EntityEquipmentUpdateS2c::ID => {
                let p = frame.decode::<EntityEquipmentUpdateS2c>()?;
                write(encoder, play_out::SET_EQUIPMENT, |out| {
                    p.entity_id.encode(&mut *out)?;
                    for (index, entry) in p.equipment.iter().enumerate() {
                        (entry.slot as u8
                            | if index + 1 < p.equipment.len() {
                                128
                            } else {
                                0
                            })
                        .encode(&mut *out)?;
                        items::stack(&entry.item, out)?;
                    }
                    Ok(())
                })?;
            }
            MoveRelativeS2c::ID => {
                let p = frame.decode::<MoveRelativeS2c>()?;
                write(encoder, play_out::MOVE_ENTITY_POS, |out| {
                    p.entity_id.encode(&mut *out)?;
                    VarInt(i32::from(p.on_ground)).encode(&mut *out)?;
                    p.delta.encode(out)
                })?;
            }
            RotateAndMoveRelativeS2c::ID => {
                let p = frame.decode::<RotateAndMoveRelativeS2c>()?;
                write(encoder, play_out::MOVE_ENTITY_POS_ROT, |out| {
                    p.entity_id.encode(&mut *out)?;
                    VarInt(i32::from(p.on_ground)).encode(&mut *out)?;
                    p.delta.encode(&mut *out)?;
                    p.yaw.encode(&mut *out)?;
                    p.pitch.encode(out)
                })?;
            }
            RotateS2c::ID => {
                let p = frame.decode::<RotateS2c>()?;
                write(encoder, play_out::MOVE_ENTITY_ROT, |out| {
                    p.entity_id.encode(&mut *out)?;
                    p.on_ground.encode(&mut *out)?;
                    p.yaw.encode(&mut *out)?;
                    p.pitch.encode(out)
                })?;
            }
            EntitySetHeadYawS2c::ID => {
                let p = frame.decode::<EntitySetHeadYawS2c>()?;
                write(encoder, play_out::ROTATE_HEAD, |out| {
                    p.entity_id.encode(&mut *out)?;
                    p.head_yaw.encode(out)
                })?;
            }
            EntityStatusS2c::ID => copy(encoder, play_out::ENTITY_EVENT, &frame)?,
            EntityAnimationS2c::ID => animation(frame.decode::<EntityAnimationS2c>()?, encoder)?,
            EntitiesDestroyS2c::ID => {
                for id in frame.decode::<EntitiesDestroyS2c<'_>>()?.entity_ids.iter() {
                    self.kinds.remove(&id.0);
                }
                copy(encoder, play_out::REMOVE_ENTITIES, &frame)?;
            }
            PlayerRemoveS2c::ID => copy(encoder, play_out::PLAYER_INFO_REMOVE, &frame)?,
            EntityPositionS2c::ID => {
                let p = frame.decode::<EntityPositionS2c>()?;
                write(encoder, play_out::ENTITY_POSITION_SYNC, |out| {
                    p.entity_id.encode(&mut *out)?;
                    VarInt(0).encode(&mut *out)?; // Linear path.
                    p.position.encode(&mut *out)?;
                    p.yaw.to_degrees().encode(&mut *out)?;
                    p.pitch.to_degrees().encode(&mut *out)?;
                    p.yaw.to_degrees().encode(&mut *out)?;
                    p.on_ground.encode(out)
                })?;
            }
            EntityVelocityUpdateS2c::ID => {
                let p = frame.decode::<EntityVelocityUpdateS2c>()?;
                write(encoder, play_out::SET_ENTITY_MOTION, |out| {
                    p.entity_id.encode(&mut *out)?;
                    velocity(p.velocity, out)
                })?;
            }
            EntityDamageS2c::ID => {
                let p = frame.decode::<EntityDamageS2c>()?;
                write(encoder, play_out::DAMAGE_EVENT, |out| {
                    p.entity_id.encode(&mut *out)?;
                    VarInt(34).encode(&mut *out)?; // player_attack in the 26.4.1 damage registry.
                    p.source_cause_id.encode(&mut *out)?;
                    p.source_direct_id.encode(&mut *out)?;
                    p.source_pos.encode(out)
                })?;
            }
            EntityAttributesS2c::ID => {
                let p = frame.decode::<EntityAttributesS2c<'_>>()?;
                let Some(speed) = p
                    .properties
                    .iter()
                    .find(|property| property.key.as_str() == "minecraft:generic.attack_speed")
                else {
                    return Ok(());
                };
                write(encoder, play_out::UPDATE_ATTRIBUTES, |out| {
                    p.entity_id.encode(&mut *out)?;
                    VarInt(1).encode(&mut *out)?;
                    VarInt(5).encode(&mut *out)?; // minecraft:attack_speed
                    speed.value.encode(&mut *out)?;
                    VarInt(0).encode(out)
                })?;
            }
            PlayerListS2c::ID => player_list(frame.decode::<PlayerListS2c<'_>>()?, encoder)?,
            _ => {}
        }
        Ok(())
    }
}

fn spawn(encoder: &mut PacketEncoder, kind: i32, p: EntitySpawnS2c) -> Result<()> {
    write(encoder, play_out::ADD_ENTITY, |out| {
        p.entity_id.encode(&mut *out)?;
        p.object_uuid.encode(&mut *out)?;
        VarInt(kind).encode(&mut *out)?;
        p.position.encode(&mut *out)?;
        velocity(p.velocity, out)?;
        p.pitch.encode(&mut *out)?;
        p.yaw.encode(&mut *out)?;
        p.head_yaw.encode(&mut *out)?;
        p.data.encode(out)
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

fn animation(p: EntityAnimationS2c, encoder: &mut PacketEncoder) -> Result<()> {
    let action = match p.animation {
        0 | 3 => {
            return write(encoder, play_out::SWING_ANIMATION, |out| {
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
    write(encoder, play_out::ANIMATE, |out| {
        p.entity_id.encode(&mut *out)?;
        action.encode(out)
    })
}

/// Translates the metadata Skyforge relies on and leaves out the rest, since
/// field numbers and types differ between releases.
fn metadata(
    entity: EntityKind,
    p: EntityTrackerUpdateS2c<'_>,
    encoder: &mut PacketEncoder,
) -> Result<()> {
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
        // The 1.20.1 field and type, then the 26.4.1 field and type.
        let field = match (index, kind) {
            (_, 0) => {
                u8::decode(&mut source)?.encode(&mut value)?;
                match index {
                    0 => Some((0, 0)),
                    8 if living => Some((8, 0)),
                    17 if player => Some((16, 0)),
                    18 if player => Some((15, 42)),
                    _ => None,
                }
            }
            (_, 3) => {
                f32::decode(&mut source)?.encode(&mut value)?;
                (index == 9 && living).then_some((9, 3))
            }
            (_, 6) => {
                let content = Option::<Text>::decode(&mut source)?;
                content.is_some().encode(&mut value)?;
                if let Some(content) = content {
                    text(&content, &mut value)?;
                }
                (index == 2).then_some((2, 6))
            }
            (_, 7) => {
                items::stack(&ItemStack::decode(&mut source)?, &mut value)?;
                (index == 8 && !living).then_some((8, 7))
            }
            (_, 8) => {
                bool::decode(&mut source)?.encode(&mut value)?;
                (3..=5).contains(&index).then_some((index, 8))
            }
            (_, 20) => {
                VarInt::decode(&mut source)?.encode(&mut value)?;
                (index == 6).then_some((6, 20))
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
        write(encoder, play_out::SET_ENTITY_DATA, |out| {
            p.entity_id.encode(&mut *out)?;
            out.extend_from_slice(&data);
            255u8.encode(out)
        })?;
    }
    Ok(())
}

fn player_list(p: PlayerListS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    write(encoder, play_out::PLAYER_INFO_UPDATE, |out| {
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
                    text(value, out)?;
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
        metadata(kind, packet, &mut encoder).unwrap();
        let mut decoder = PacketDecoder::new();
        decoder.queue_bytes(encoder.take());
        let frame = decoder.try_next_packet().unwrap()?;
        assert_eq!(frame.id, play_out::SET_ENTITY_DATA);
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
