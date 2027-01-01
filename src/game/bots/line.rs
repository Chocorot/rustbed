//! The connection of a bot. The server writes to it what it writes to any client, and
//! reads from it what the bot's program answered.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use bytes::{Bytes, BytesMut};
use rustbed_feed::{Packet as Sent, Told};
use valence::client::{ClientBundle, ClientBundleArgs, ClientConnection, ReceivedPacket};
use valence::prelude::*;
use valence::protocol::packets::play::{
    CloseScreenS2c, DamageTiltS2c, EntityVelocityUpdateS2c, ExplosionS2c, HealthUpdateS2c,
    KeepAliveC2s, KeepAliveS2c, OpenScreenS2c, PlaySoundS2c, PlayerPositionLookS2c,
    UpdateSelectedSlotS2c, WorldEventS2c,
};
use valence::protocol::sound::SoundId;
use valence::protocol::{Decode, Encode, Packet, PacketEncoder, VarInt};

/// The world event of a broken block.
const BROKEN: i32 = 2001;

#[derive(Default)]
struct Ends {
    told: Vec<Told>,
    packets: VecDeque<ReceivedPacket>,
    ping: i32,
}

/// Both ends of the connection share this.
#[derive(Component, Clone, Default)]
pub struct Line(Arc<Mutex<Ends>>);

impl Line {
    fn ends(&self) -> MutexGuard<'_, Ends> {
        self.0.lock().expect("no one panics with it")
    }

    /// What the server has said since the last call.
    pub(super) fn listen(&self) -> Vec<Told> {
        std::mem::take(&mut self.ends().told)
    }

    /// Passes on what the bot's client sends.
    pub(super) fn send(&self, packets: Vec<Sent>, ping: i32) {
        let mut ends = self.ends();
        ends.ping = ping;
        let packets = packets.into_iter().map(|packet| ReceivedPacket {
            timestamp: Instant::now(),
            id: packet.id,
            body: Bytes::from(packet.body),
        });
        ends.packets.extend(packets);
    }

    pub(super) fn ping(&self) -> i32 {
        self.ends().ping
    }

    /// The parts of a client, for `Commands::spawn`.
    pub(super) fn client(&self, name: &str, uuid: Uuid) -> ClientBundle {
        ClientBundle::new(ClientBundleArgs {
            username: name.to_owned(),
            uuid,
            ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            properties: Vec::new(),
            conn: Box::new(self.clone()),
            enc: PacketEncoder::new(),
        })
    }
}

/// A packet as a feed has it.
pub fn packet<P: Packet + Encode>(packet: &P) -> Option<Sent> {
    let mut body = Vec::with_capacity(32);
    packet.encode(&mut body).ok()?;
    Some(Sent { id: P::ID, body })
}

/// Reads one packet, or `None` if it is of no use to a bot.
fn read(id: i32, mut body: &[u8]) -> Option<Told> {
    fn decode<'a, P: Packet + Decode<'a>>(body: &mut &'a [u8]) -> Option<P> {
        P::decode(body).ok()
    }
    let body = &mut body;
    Some(match id {
        PlayerPositionLookS2c::ID => {
            let packet: PlayerPositionLookS2c = decode(body)?;
            let flags = packet.flags;
            Told::Teleport {
                position: packet.position.to_array(),
                yaw: packet.yaw,
                pitch: packet.pitch,
                relative: [
                    flags.x(),
                    flags.y(),
                    flags.z(),
                    flags.y_rot(),
                    flags.x_rot(),
                ],
                id: packet.teleport_id.0,
            }
        }
        EntityVelocityUpdateS2c::ID => {
            let packet: EntityVelocityUpdateS2c = decode(body)?;
            if packet.entity_id.0 != 0 {
                return None;
            }
            Told::Push(packet.velocity.0.map(|speed| f64::from(speed) / 8000.0))
        }
        ExplosionS2c::ID => {
            let packet: ExplosionS2c = decode(body)?;
            Told::Blast {
                at: packet.pos.to_array(),
                push: packet.player_motion.as_dvec3().to_array(),
            }
        }
        HealthUpdateS2c::ID => Told::Health(decode::<HealthUpdateS2c>(body)?.health),
        OpenScreenS2c::ID => Told::Opened(decode::<OpenScreenS2c>(body)?.window_id.0 as u8),
        CloseScreenS2c::ID => Told::Closed,
        UpdateSelectedSlotS2c::ID => Told::Slot(decode::<UpdateSelectedSlotS2c>(body)?.slot),
        DamageTiltS2c::ID => Told::Tilt(decode::<DamageTiltS2c>(body)?.yaw),
        PlaySoundS2c::ID => {
            let packet: PlaySoundS2c = decode(body)?;
            let SoundId::Direct { id, .. } = packet.id else {
                return None;
            };
            Told::Sound {
                name: id.path().to_owned(),
                at: (packet.position.as_dvec3() / 8.0).to_array(),
                volume: packet.volume,
            }
        }
        WorldEventS2c::ID => {
            let packet: WorldEventS2c = decode(body)?;
            let pos = packet.location;
            (packet.event == BROKEN).then_some(Told::Broke([pos.x, pos.y, pos.z]))?
        }
        _ => return None,
    })
}

impl ClientConnection for Line {
    /// The packets are neither compressed nor encrypted, and always whole.
    fn try_send(&mut self, bytes: BytesMut) -> anyhow::Result<()> {
        let mut ends = self.ends();
        let mut rest = &bytes[..];
        while !rest.is_empty() {
            let length = VarInt::decode(&mut rest)?.0 as usize;
            anyhow::ensure!(length <= rest.len(), "half a packet");
            let (mut body, after) = rest.split_at(length);
            rest = after;
            let id = VarInt::decode(&mut body)?.0;
            if id == KeepAliveS2c::ID {
                // Nobody has to think about this one.
                let id = KeepAliveS2c::decode(&mut body)?.id;
                let answer = packet(&KeepAliveC2s { id });
                let answer = answer.map(|answer| ReceivedPacket {
                    timestamp: Instant::now(),
                    id: answer.id,
                    body: Bytes::from(answer.body),
                });
                ends.packets.extend(answer);
            } else if let Some(told) = read(id, body) {
                ends.told.push(told);
            }
        }
        Ok(())
    }

    fn try_recv(&mut self) -> anyhow::Result<Option<ReceivedPacket>> {
        Ok(self.ends().packets.pop_front())
    }

    fn len(&self) -> usize {
        self.ends().packets.len()
    }
}
