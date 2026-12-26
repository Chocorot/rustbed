//! Puts the packets about an entity after the one that shows it.
//!
//! Valence shows an entity where it was a tick ago and sends its move of this
//! tick next. It groups what it sends by place with a sort that does not keep
//! the order, so the move can come first. A client ignores it then, and draws
//! the entity in the wrong place until the next teleport.

use std::collections::{HashMap, HashSet};

use anyhow::{ensure, Result};
use bytes::BytesMut;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::*;
use valence::protocol::{Decode, Packet, PacketDecoder, VarInt};

/// A packet as the game wrote it, and what is in it.
pub(super) struct Sent {
    pub raw: BytesMut,
    pub frame: PacketFrame,
}

#[derive(Default)]
pub(super) struct Order {
    /// The entities that the client has, without its own player.
    shown: HashSet<i32>,
}

/// What a packet does with one entity.
pub(super) enum About {
    Shows(i32),
    Changes(i32),
}

pub(super) fn about(frame: &PacketFrame) -> Result<Option<About>> {
    let mut body = &frame.body[..];
    Ok(match frame.id {
        PlayerSpawnS2c::ID | EntitySpawnS2c::ID | ExperienceOrbSpawnS2c::ID => {
            Some(About::Shows(VarInt::decode(&mut body)?.0))
        }
        MoveRelativeS2c::ID
        | RotateAndMoveRelativeS2c::ID
        | RotateS2c::ID
        | EntityPositionS2c::ID
        | EntitySetHeadYawS2c::ID
        | EntityVelocityUpdateS2c::ID
        | EntityTrackerUpdateS2c::ID
        | EntityEquipmentUpdateS2c::ID
        | EntityAttributesS2c::ID
        | EntityAnimationS2c::ID => Some(About::Changes(VarInt::decode(&mut body)?.0)),
        _ => None,
    })
}

impl Order {
    /// Takes one batch of the game's packets apart.
    pub fn arrange(
        &mut self,
        mut batch: BytesMut,
        internal: &mut PacketDecoder,
    ) -> Result<Vec<Sent>> {
        let mut sent = Vec::new();
        let mut early: HashMap<i32, Vec<Sent>> = HashMap::new();
        while !batch.is_empty() {
            let mut rest = &batch[..];
            let length = usize::try_from(VarInt::decode(&mut rest)?.0)?;
            let end = batch.len() - rest.len() + length;
            ensure!(end <= batch.len(), "the game sent part of a packet");
            let raw = batch.split_to(end);
            internal.queue_slice(&raw);
            let Some(frame) = internal.try_next_packet()? else {
                continue;
            };
            let packet = Sent { raw, frame };
            match about(&packet.frame)? {
                // The client's own player is 0 and always there.
                Some(About::Changes(id)) if id != 0 && !self.shown.contains(&id) => {
                    early.entry(id).or_default().push(packet);
                    continue;
                }
                Some(About::Shows(id)) => {
                    self.shown.insert(id);
                    sent.push(packet);
                    sent.extend(early.remove(&id).into_iter().flatten());
                    continue;
                }
                _ => {}
            }
            if packet.frame.id == EntitiesDestroyS2c::ID {
                for id in packet
                    .frame
                    .decode::<EntitiesDestroyS2c<'_>>()?
                    .entity_ids
                    .iter()
                {
                    self.shown.remove(&id.0);
                }
            }
            sent.push(packet);
        }
        // What is left is about entities that the client does not have.
        Ok(sent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use valence::prelude::*;
    use valence::protocol::{ByteAngle, PacketEncoder, WritePacket};

    fn show(id: i32) -> PlayerSpawnS2c {
        PlayerSpawnS2c {
            entity_id: VarInt(id),
            player_uuid: Uuid::from_u128(7),
            position: DVec3::new(0.5, 93.0, 8.5),
            yaw: ByteAngle(0),
            pitch: ByteAngle(0),
        }
    }

    fn teleport(id: i32) -> EntityPositionS2c {
        EntityPositionS2c {
            entity_id: VarInt(id),
            position: DVec3::new(-32.5, 65.0, -83.5),
            yaw: ByteAngle(0),
            pitch: ByteAngle(0),
            on_ground: true,
        }
    }

    fn arranged(order: &mut Order, write: impl FnOnce(&mut PacketEncoder)) -> Vec<i32> {
        let mut encoder = PacketEncoder::new();
        write(&mut encoder);
        let mut decoder = PacketDecoder::new();
        let sent = order.arrange(encoder.take(), &mut decoder).unwrap();
        sent.iter().map(|packet| packet.frame.id).collect()
    }

    #[test]
    fn a_move_that_comes_before_its_entity_waits_for_it() {
        let mut order = Order::default();
        let ids = arranged(&mut order, |out| {
            out.write_packet(&teleport(5));
            out.write_packet(&show(6));
            out.write_packet(&show(5));
        });
        let (shows, moves) = (PlayerSpawnS2c::ID, EntityPositionS2c::ID);
        assert_eq!(ids, [shows, shows, moves]);
    }

    #[test]
    fn a_move_of_an_entity_that_is_there_stays_where_it_is() {
        let mut order = Order::default();
        arranged(&mut order, |out| out.write_packet(&show(5)));
        // Shown anew at the end of the tick, where the move has led already.
        let ids = arranged(&mut order, |out| {
            out.write_packet(&teleport(5));
            out.write_packet(&EntitiesDestroyS2c {
                entity_ids: vec![VarInt(5)].into(),
            });
            out.write_packet(&show(5));
            out.write_packet(&teleport(0));
        });
        let (shows, moves) = (PlayerSpawnS2c::ID, EntityPositionS2c::ID);
        assert_eq!(ids, [moves, EntitiesDestroyS2c::ID, shows, moves]);
    }
}
