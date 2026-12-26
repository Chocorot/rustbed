//! Every translated release against the real listener and game, with a client
//! that reads each packet field by field, plus checks of the version tables.
//!
//! The layouts and the numbers below come from minecraft-data, `PicoLimbo` and
//! the official data reports, not from the adapter, so that the two can
//! disagree.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::Value as Json;
use valence::entity::{EntityKind, OnGround};
use valence::event_loop::PacketEvent;
use valence::keepalive::KeepaliveSettings;
use valence::math::{DVec3, IVec3, Vec3};
use valence::nbt::{self, Compound, List, Value};
use valence::prelude::bevy_ecs::schedule::ExecutorKind;
use valence::prelude::*;
use valence::protocol::decode::PacketFrame;
use valence::protocol::packets::play::chunk_delta_update_s2c::ChunkDeltaUpdateEntry;
use valence::protocol::packets::play::click_slot_c2s::{ClickMode, SlotChange};
use valence::protocol::packets::play::entity_attributes_s2c::AttributeProperty;
use valence::protocol::packets::play::entity_equipment_update_s2c::EquipmentEntry;
use valence::protocol::packets::play::open_screen_s2c::WindowType;
use valence::protocol::packets::play::player_abilities_s2c::PlayerAbilitiesFlags;
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::player_position_look_s2c::PlayerPositionLookFlags;
use valence::protocol::packets::play::scoreboard_display_s2c::ScoreboardPosition;
use valence::protocol::packets::play::scoreboard_objective_update_s2c::{
    ObjectiveMode, ObjectiveRenderType,
};
use valence::protocol::packets::play::scoreboard_player_update_s2c::ScoreboardPlayerUpdateAction;
use valence::protocol::packets::play::*;
use valence::protocol::sound::{Sound, SoundCategory, SoundId};
use valence::protocol::{
    Bounded, ByteAngle, ChunkSectionPos, Decode, Encode, FixedBitSet, Packet, PacketDecoder,
    PacketEncoder, RawBytes, VarInt, Velocity, WritePacket,
};
use valence::testing::{self, MockClientHelper};
use valence::CompressionThreshold;

use super::super::{releases, write as frame, Network};
use super::table::*;
use super::tables::{In, Out, IN};
use super::{items, world};
use crate::arena::{Mode, LOBBY};
use crate::game::GamePlugin;

mod checked;
mod extra;
mod feel;
mod pairs;

/// A number by the first protocol that uses it.
type Since = &'static [(i32, i32)];

fn since(values: Since, protocol: i32) -> i32 {
    let found = values.iter().rev().find(|(first, _)| *first <= protocol);
    found.map_or(-1, |(_, value)| *value)
}

#[rustfmt::skip]
mod known {
    use super::Since;

    // Packet IDs.
    pub const LOGIN: Since = &[(107, 35), (393, 37), (573, 38), (735, 37), (751, 36), (755, 38), (759, 35), (760, 37), (761, 36), (762, 40), (764, 41), (766, 43), (768, 44), (770, 43), (773, 48), (775, 49), (777, 50), (778, 51)];
    pub const CHUNK: Since = &[(107, 32), (393, 34), (477, 33), (573, 34), (735, 33), (751, 32), (755, 34), (759, 31), (760, 33), (761, 32), (762, 36), (764, 37), (766, 39), (768, 40), (770, 39), (773, 44), (775, 45), (777, 46), (778, 47)];
    pub const CONTENTS: Since = &[(107, 20), (393, 21), (477, 20), (573, 21), (735, 20), (751, 19), (755, 20), (759, 17), (761, 16), (762, 18), (764, 19), (770, 18), (778, 19)];
    pub const PING: Since = &[(107, 31), (393, 33), (477, 32), (573, 33), (735, 32), (751, 31), (755, 33), (759, 30), (760, 32), (761, 31), (762, 35), (764, 36), (766, 38), (768, 39), (770, 38), (773, 43), (775, 44), (777, 45), (778, 46)];
    pub const KICK: Since = &[(107, 26), (393, 27), (477, 26), (573, 27), (735, 26), (751, 25), (755, 26), (759, 23), (760, 25), (761, 23), (762, 26), (764, 27), (766, 29), (770, 28), (773, 32), (778, 33)];
    pub const PONG: Since = &[(107, 11), (335, 12), (338, 11), (393, 14), (477, 15), (735, 16), (755, 15), (759, 17), (760, 18), (761, 17), (762, 18), (764, 20), (765, 21), (766, 24), (768, 26), (771, 27), (775, 28)];
    pub const CONFIRM: Since = &[(107, 0)];
    pub const MOVE: Since = &[(107, 12), (335, 14), (338, 13), (393, 16), (477, 17), (735, 18), (755, 17), (759, 19), (760, 20), (761, 19), (762, 20), (764, 22), (765, 23), (766, 26), (768, 28), (771, 29), (775, 30)];
    pub const PLACE: Since = &[(107, 28), (335, 31), (393, 41), (477, 44), (735, 45), (751, 46), (759, 48), (760, 49), (764, 52), (765, 53), (766, 56), (768, 58), (769, 60), (770, 62), (771, 63), (775, 66)];
    pub const SAY: Since = &[(107, 2), (335, 3), (338, 2), (477, 3), (760, 4), (768, 5), (771, 6), (775, 7)];

    // Items, block states, entity kinds and other registry entries.
    pub const SWORD: Since = &[(107, 268), (393, 480), (401, 485), (477, 533), (735, 587), (751, 583), (755, 699), (759, 735), (761, 752), (762, 773), (764, 777), (765, 814), (766, 817), (767, 818), (768, 840), (769, 849), (770, 858), (771, 875), (773, 911), (775, 912), (776, 939), (777, 1025), (778, 1048)];
    pub const WOOL: Since = &[(107, 574), (393, 1097), (477, 1397), (735, 1398), (755, 1454), (759, 1652), (761, 2010), (762, 2057), (764, 2061), (768, 2104), (770, 2107), (775, 2307), (777, 2423)];
    pub const BRICKS: Since = &[(107, 1568), (393, 3983), (401, 3984), (477, 4481), (735, 4495), (755, 4564), (759, 4868), (761, 6308), (762, 6534), (764, 6538), (765, 6537), (768, 6767), (769, 6770), (770, 6780), (773, 7553), (775, 7754), (777, 9488), (778, 9901)];
    pub const PLAYER: Since = &[(477, 100), (573, 101), (735, 105), (751, 106), (755, 111), (759, 116), (761, 117), (762, 122), (765, 124), (766, 128), (768, 148), (769, 147), (770, 148), (771, 149), (773, 151), (774, 155), (776, 156), (777, 159), (778, 161)];
    pub const VILLAGER: Since = &[(107, 120), (393, 79), (477, 84), (573, 85), (735, 92), (751, 93), (755, 98), (759, 102), (761, 103), (762, 108), (765, 109), (766, 113), (768, 133), (769, 132), (770, 133), (771, 134), (773, 136), (774, 139), (776, 140), (777, 143), (778, 145)];
    /// Before 1.14 this is the number of the object kind.
    pub const DROP: Since = &[(107, 2), (477, 34), (573, 35), (735, 37), (755, 41), (759, 44), (761, 45), (762, 54), (765, 55), (766, 58), (768, 69), (769, 68), (771, 69), (773, 70), (774, 71), (777, 72), (778, 74)];
    pub const NAME: Since = &[(766, 5), (774, 6)];
    pub const LORE: Since = &[(766, 7), (768, 8), (774, 11)];
    // Item components, from minecraft-data and the 26.x registry reports.
    pub const ENCHANTED: Since = &[(766, 9), (768, 10), (774, 13)];
    pub const GLINT: Since = &[(766, 18), (768, 19), (770, 18), (774, 21)];
    pub const DYED: Since = &[(766, 24), (768, 34), (770, 35), (774, 42), (775, 44), (777, 47), (778, 48)];
    pub const POTION: Since = &[(766, 31), (768, 41), (770, 42), (774, 49), (775, 51), (777, 53), (778, 54)];
    pub const UNBREAKABLE: Since = &[(766, 4)];
    /// Hides the extra lines until 1.21.4, and lists what is hidden after.
    pub const TOOLTIP: Since = &[(766, 14), (768, 15), (774, 18)];
    pub const MODIFIERS: Since = &[(766, 12), (768, 13), (774, 16)];
    pub const HASTE: Since = &[(766, 4), (776, 5)];
    pub const STAND: Since = &[(393, 1), (759, 2), (766, 3), (768, 5)];
    pub const ARROW: Since = &[(393, 2), (759, 3), (766, 4), (768, 6)];
    pub const TNT: Since = &[(393, 55), (477, 58), (573, 59), (735, 63), (751, 64), (755, 69), (759, 72), (761, 73), (762, 101), (765, 102), (766, 106), (768, 126), (769, 125), (770, 126), (771, 127), (773, 129), (774, 132), (776, 133), (777, 136), (778, 138)];
    pub const DRAGON: Since = &[(393, 17), (477, 18), (573, 19), (755, 20), (759, 22), (761, 23), (762, 27), (765, 28), (766, 31), (768, 42), (769, 41), (773, 42), (774, 43), (777, 44)];
    pub const BOLT: Since = &[(393, 91), (477, 99), (573, 100), (735, 41), (755, 45), (759, 48), (761, 49), (762, 59), (765, 60), (766, 64), (768, 75), (769, 74), (771, 75), (773, 76), (774, 77), (777, 78), (778, 80)];
    pub const FALLING: Since = &[(393, 24), (477, 25), (573, 26), (755, 27), (759, 29), (761, 30), (762, 36), (765, 37), (766, 40), (768, 50), (769, 49), (773, 50), (774, 51), (777, 52)];
    pub const PEARL: Since = &[(393, 75), (477, 79), (573, 80), (735, 84), (751, 85), (755, 90), (759, 94), (761, 95), (762, 28), (765, 29), (766, 32), (768, 43), (769, 42), (773, 43), (774, 44), (777, 45)];
    pub const FLAME: Since = &[(393, 23), (477, 26), (755, 28), (757, 27), (759, 28), (765, 30), (766, 31), (773, 32), (776, 39), (778, 40)];
    pub const DUST: Since = &[(393, 11), (477, 14), (755, 15), (757, 14), (766, 13), (773, 14), (776, 21)];
    pub const CRACK: Since = &[(393, 3), (755, 4), (757, 2), (766, 1)];
    pub const CHEST: Since = &[(393, 142), (477, 145), (735, 147), (755, 153), (759, 162), (761, 167), (762, 176), (764, 177), (768, 185), (770, 188), (773, 200), (775, 201), (777, 245)];
    pub const PEARL_ITEM: Since = &[(393, 619), (401, 624), (477, 682), (735, 744), (755, 858), (759, 897), (761, 925), (762, 948), (764, 952), (765, 990), (766, 993), (768, 1033), (769, 1042), (770, 1053), (771, 1070), (773, 1115), (775, 1116), (776, 1144), (777, 1265), (778, 1289)];
    pub const SPEED: Since = &[(766, 17), (767, 21), (771, 22), (776, 26)];
    pub const HEALTH: Since = &[(766, 16), (767, 18), (771, 19), (776, 23)];
    pub const ARMOR: Since = &[(766, 0), (776, 1)];
    pub const MINING: Since = &[(767, 19), (771, 20), (776, 24)];
    pub const BED: Since = &[(757, 23), (761, 24), (768, 25), (776, -1)];
}

/// 1.21 added the rotation to using an item.
const V1_21: i32 = 767;
const COMPRESSION: i32 = 256;
const PATIENCE: Duration = Duration::from_secs(5);
const DONE: &str = "end of step";

#[derive(Resource, Default)]
struct Heard(Vec<(Entity, i32, Vec<u8>)>);

fn listen(mut events: EventReader<PacketEvent>, mut heard: ResMut<Heard>) {
    for event in events.read() {
        heard
            .0
            .push((event.client, event.id, event.data.as_ref().to_vec()));
    }
}

/// One game, shared by all releases.
struct Server {
    app: App,
    address: SocketAddr,
    /// A player who stays in the lobby, so that the others see one.
    observer: MockClientHelper,
}

impl Server {
    fn start() -> Result<Self> {
        let network = Network::bind("127.0.0.1:0".parse()?, true)?;
        let address = network
            .listener
            .lock()
            .unwrap()
            .as_ref()
            .context("no listener")?
            .local_addr()?;
        let mut app = App::new();
        testing::add_plugins(&mut app);
        app.add_plugins(network)
            .add_plugins(GamePlugin { development: true })
            // A mock client never answers, so it must not be asked.
            .insert_resource(KeepaliveSettings {
                period: Duration::from_secs(3600),
            })
            .init_resource::<Heard>()
            .add_systems(Update, listen);
        app.update();
        // Many of these servers run at once. With the threads of Bevy they spend
        // most of the time waking each other. The tests of the game keep them, and
        // the first update has to start them.
        for (_, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
            schedule.set_executor_kind(ExecutorKind::SingleThreaded);
        }
        let (client, observer) = testing::create_mock_client("Observer");
        app.world_mut().spawn(client);
        app.update();
        Ok(Self {
            app,
            address,
            observer,
        })
    }

    fn tick(&mut self) {
        self.app.update();
        self.observer.clear_received();
    }

    fn player(&mut self, name: &str) -> Option<Entity> {
        let world = self.app.world_mut();
        let mut players = world.query_filtered::<(Entity, &Username), With<Client>>();
        players
            .iter(world)
            .find_map(|(entity, username)| (username.0 == name).then_some(entity))
    }

    fn send(&mut self, player: Entity, packet: &(impl Packet + Encode)) -> Result<()> {
        let mut client = self
            .app
            .world_mut()
            .get_mut::<Client>(player)
            .context("the player left the game")?;
        client.write_packet(packet);
        Ok(())
    }
}

/// Reads a packet body and rejects anything that does not fit.
struct Body<'a>(&'a [u8]);

impl<'a> Body<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        ensure!(length <= self.0.len(), "packet ends early");
        let (head, tail) = self.0.split_at(length);
        self.0 = tail;
        Ok(head)
    }

    fn get<T: Decode<'a>>(&mut self) -> Result<T> {
        T::decode(&mut self.0)
    }

    fn u8(&mut self) -> Result<u8> {
        self.get()
    }

    fn i8(&mut self) -> Result<i8> {
        self.get()
    }

    fn bool(&mut self) -> Result<bool> {
        let byte = self.u8()?;
        ensure!(byte < 2, "boolean is {byte}");
        Ok(byte == 1)
    }

    fn i16(&mut self) -> Result<i16> {
        self.get()
    }

    fn i32(&mut self) -> Result<i32> {
        self.get()
    }

    fn i64(&mut self) -> Result<i64> {
        self.get()
    }

    fn f32(&mut self) -> Result<f32> {
        self.get()
    }

    fn f64(&mut self) -> Result<f64> {
        self.get()
    }

    fn var(&mut self) -> Result<i32> {
        Ok(self.get::<VarInt>()?.0)
    }

    fn count(&mut self) -> Result<usize> {
        let count = usize::try_from(self.var()?)?;
        ensure!(count <= self.0.len(), "count of {count} is too large");
        Ok(count)
    }

    fn string(&mut self) -> Result<String> {
        Ok(self.get::<&str>()?.to_owned())
    }

    fn uuid(&mut self) -> Result<()> {
        self.take(16).map(drop)
    }

    fn xyz(&mut self) -> Result<[f64; 3]> {
        Ok([self.f64()?, self.f64()?, self.f64()?])
    }

    /// NBT with a named root, as used until 1.20.1. A lone zero is nothing.
    fn named_nbt(&mut self) -> Result<Compound> {
        if self.0.first() == Some(&0) {
            self.u8()?;
            return Ok(Compound::new());
        }
        ensure!(self.0.first() == Some(&10), "expected a compound");
        Ok(nbt::from_binary::<String>(&mut self.0)?.0)
    }

    /// NBT without a root name, as used since 1.20.2.
    fn nbt(&mut self) -> Result<Value> {
        Ok(match self.u8()? {
            0 => Value::Compound(Compound::new()),
            8 => {
                let length = u16::from_be_bytes([self.u8()?, self.u8()?]);
                Value::String(std::str::from_utf8(self.take(length.into())?)?.to_owned())
            }
            10 => {
                let mut named = vec![10, 0, 0];
                named.extend_from_slice(self.0);
                let mut rest = named.as_slice();
                let compound = nbt::from_binary::<String>(&mut rest)?.0;
                let used = named.len() - rest.len() - 3;
                self.take(used)?;
                Value::Compound(compound)
            }
            tag => bail!("unexpected NBT tag {tag}"),
        })
    }

    fn done(&self) -> Result<()> {
        ensure!(self.0.is_empty(), "{} bytes left over", self.0.len());
        Ok(())
    }
}

/// The words of a component in NBT: a string, or a compound with `text`, style
/// and more components in `extra`.
fn flat(value: &Value) -> Result<String> {
    let component = match value {
        Value::String(text) => return Ok(text.clone()),
        Value::Compound(component) => component,
        other => bail!("text is {other:?}"),
    };
    let mut out = String::new();
    for (key, value) in component.iter() {
        match (key.as_str(), value) {
            ("text", Value::String(text)) => out.insert_str(0, text),
            ("color", Value::String(_)) => {}
            ("bold" | "italic" | "underlined" | "strikethrough" | "obfuscated", Value::Byte(_)) => {
            }
            ("extra", Value::List(List::Compound(more))) => {
                for part in more {
                    out += &flat(&Value::Compound(part.clone()))?;
                }
            }
            other => bail!("text has {other:?}"),
        }
    }
    ensure!(
        component.contains_key("text"),
        "text without words: {component:?}"
    );
    Ok(out)
}

/// The text of a JSON component.
fn plain(json: &str) -> Result<String> {
    let value: Json = serde_json::from_str(json).with_context(|| format!("not JSON: {json}"))?;
    let text = value.as_str().or_else(|| value["text"].as_str());
    Ok(text.context("component without text")?.to_owned())
}

/// What the client learns about the world, to check chunks against it.
#[derive(Default)]
struct Seen {
    registries: HashMap<String, Vec<String>>,
    states: BTreeSet<i32>,
    biomes: BTreeSet<i32>,
    beds: Vec<(i32, i32)>,
    chunks: usize,
    lights: usize,
}

impl Seen {
    fn index(&self, registry: &str, entry: &str) -> Option<i32> {
        let entries = self.registries.get(registry)?;
        let found = entries.iter().position(|name| name == entry)?;
        Some(found as i32)
    }

    /// The registries in one piece, as sent until 1.20.4.
    fn codec(&mut self, codec: &Compound) -> Result<()> {
        for (name, registry) in codec.iter() {
            let Value::Compound(registry) = registry else {
                continue;
            };
            let entries = match registry.get("value") {
                Some(Value::List(List::Compound(entries))) => entries.as_slice(),
                _ => &[],
            };
            let mut names = Vec::new();
            for entry in entries {
                match (entry.get("id"), entry.get("name")) {
                    (Some(Value::Int(id)), Some(Value::String(name))) => {
                        names.push((*id, name.clone()))
                    }
                    _ => bail!("registry entry without name"),
                }
            }
            names.sort();
            self.registries
                .insert(name.clone(), names.into_iter().map(|e| e.1).collect());
        }
        Ok(())
    }
}

struct Peer {
    stream: TcpStream,
    decoder: PacketDecoder,
    encoder: PacketEncoder,
    protocol: i32,
    table: &'static Table,
    /// The number of the client's own player.
    own: i32,
    seen: Seen,
    /// Every teleport so far, which a client has to confirm in turn.
    teleports: Vec<i32>,
    /// Whether players may also jump and change their game mode.
    lenient: bool,
}

impl Peer {
    fn connect(address: SocketAddr, table: &'static Table, next: i32) -> Result<Self> {
        let stream = TcpStream::connect(address)?;
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        let mut peer = Self {
            stream,
            decoder: PacketDecoder::new(),
            encoder: PacketEncoder::new(),
            protocol: table.protocol,
            table,
            own: 0,
            seen: Seen::default(),
            teleports: Vec::new(),
            lenient: false,
        };
        let protocol = table.protocol;
        peer.send(0, |out| {
            VarInt(protocol).encode(&mut *out)?;
            "127.0.0.1".encode(&mut *out)?;
            address.port().encode(&mut *out)?;
            VarInt(next).encode(out)
        })?;
        Ok(peer)
    }

    fn send(&mut self, id: i32, body: impl FnOnce(&mut Vec<u8>) -> Result<()>) -> Result<()> {
        ensure!(id >= 0, "no packet ID");
        frame(&mut self.encoder, id, body)?;
        let bytes = self.encoder.take();
        let mut rest = &bytes[..];
        let started = Instant::now();
        while !rest.is_empty() {
            match self.stream.write(rest) {
                Ok(written) => rest = &rest[written..],
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    ensure!(started.elapsed() < PATIENCE, "server stopped reading");
                    std::thread::yield_now();
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    /// Runs the game until the next packet arrives.
    fn receive(&mut self, server: &mut Server) -> Result<(i32, Vec<u8>)> {
        let started = Instant::now();
        let mut buffer = [0; 1 << 16];
        loop {
            if let Some(packet) = self.decoder.try_next_packet()? {
                return Ok((packet.id, packet.body.to_vec()));
            }
            match self.stream.read(&mut buffer) {
                Ok(0) => bail!("server closed the connection"),
                Ok(length) => self.decoder.queue_slice(&buffer[..length]),
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    ensure!(started.elapsed() < PATIENCE, "no answer");
                    server.tick();
                    std::thread::sleep(Duration::from_micros(200));
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// Receives a packet with this ID and reads it completely.
    fn expect<T>(
        &mut self,
        server: &mut Server,
        id: i32,
        read: impl FnOnce(&mut Body) -> Result<T>,
    ) -> Result<T> {
        let (found, body) = self.receive(server)?;
        ensure!(found == id, "expected packet {id}, got {found}");
        let mut body = Body(&body);
        let value = read(&mut body).with_context(|| format!("packet {id}"))?;
        body.done().with_context(|| format!("packet {id}"))?;
        Ok(value)
    }

    fn login(&mut self, server: &mut Server, name: &str, known: bool) -> Result<()> {
        let protocol = self.protocol;
        self.send(0, |out| {
            name.encode(&mut *out)?;
            if (V1_19..V1_19_3).contains(&protocol) {
                false.encode(&mut *out)?; // No signature.
            }
            if protocol >= V1_20_2 {
                Uuid::nil().encode(out)?;
            } else if protocol >= V1_19_1 {
                Some(Uuid::nil()).encode(out)?;
            }
            Ok(())
        })?;
        if protocol < V26_4 {
            let threshold = self.expect(server, 3, |body| body.var())?;
            ensure!(threshold == COMPRESSION, "threshold {threshold}");
            let threshold = CompressionThreshold(threshold);
            self.decoder.set_compression(threshold);
            self.encoder.set_compression(threshold);
        }
        let answered = self.expect(server, 2, |body| {
            if protocol < V1_16 {
                Uuid::parse_str(&body.string()?)?;
            } else {
                body.uuid()?;
            }
            let answered = body.string()?;
            if protocol >= V1_19 {
                ensure!(body.count()? == 0, "offline players have no skin");
            }
            if (V1_20_5..V1_21_2).contains(&protocol) {
                body.bool()?; // Strict error handling.
            }
            if protocol >= V26_2 {
                body.uuid()?; // Session.
            }
            if protocol >= V26_4 {
                ensure!(body.u8()? == 0, "unexpected connection options");
            }
            Ok(answered)
        })?;
        ensure!(answered == name, "logged in as {answered}");
        if protocol >= V1_20_2 {
            self.configure(server, known)
                .context("during configuration")?;
        }
        Ok(())
    }

    fn settings(&mut self, id: i32) -> Result<()> {
        let protocol = self.protocol;
        self.send(id, |out| {
            "en_us".encode(&mut *out)?;
            2i8.encode(&mut *out)?; // View distance.
            VarInt(0).encode(&mut *out)?; // Chat enabled.
            true.encode(&mut *out)?; // Chat colors.
            0x7fu8.encode(&mut *out)?; // Skin parts.
            VarInt(1).encode(&mut *out)?; // Right handed.
            if protocol >= V1_17 {
                false.encode(&mut *out)?; // Text filtering.
            }
            if protocol >= V1_18 {
                true.encode(&mut *out)?; // Server listings.
            }
            if protocol >= V1_21_2 {
                VarInt(0).encode(out)?; // All particles.
            }
            Ok(())
        })
    }

    fn configure(&mut self, server: &mut Server, known: bool) -> Result<()> {
        let table = self.table;
        let protocol = self.protocol;
        let serverbound = |packet: In| table.serverbound[packet as usize];
        self.send(3, |_| Ok(()))?; // Login acknowledged.
        self.settings(serverbound(In::ConfigSettings))?;
        if protocol >= V1_20_5 {
            let id = table.clientbound(Out::ConfigPacks)?;
            let packs = self.expect(server, id, |body| {
                let mut packs = Vec::new();
                for _ in 0..body.count()? {
                    packs.push((body.string()?, body.string()?, body.string()?));
                }
                Ok(packs)
            })?;
            let expected: Vec<_> = table
                .releases
                .iter()
                .map(|release| ("minecraft".into(), "core".into(), (*release).to_owned()))
                .collect();
            ensure!(packs == expected, "offered packs {packs:?}");
            let chosen = &packs[..usize::from(known)];
            self.send(serverbound(In::ConfigPacks), |out| {
                VarInt(chosen.len() as i32).encode(&mut *out)?;
                for (namespace, name, version) in chosen {
                    namespace.encode(&mut *out)?;
                    name.encode(&mut *out)?;
                    version.encode(&mut *out)?;
                }
                Ok(())
            })?;
        }

        let id = table.clientbound(Out::ConfigPayload)?;
        self.expect(server, id, |body| {
            ensure!(body.string()? == "minecraft:brand", "not the brand");
            ensure!(body.string()? == "Rustbed", "another name");
            Ok(())
        })?;
        let id = table.clientbound(Out::ConfigFeatures)?;
        self.expect(server, id, |body| {
            ensure!(body.count()? == 1, "expected one feature");
            ensure!(body.string()? == "minecraft:vanilla", "unknown feature");
            Ok(())
        })?;
        let registry = table.clientbound(Out::ConfigRegistry)?;
        let tags = table.clientbound(Out::ConfigTags)?;
        loop {
            let (id, data) = self.receive(server)?;
            let mut body = Body(&data);
            if id == registry && protocol < V1_20_5 {
                let Value::Compound(codec) = body.nbt()? else {
                    bail!("registries are not a compound");
                };
                self.seen.codec(&codec)?;
            } else if id == registry {
                let name = body.string()?;
                let mut entries = Vec::new();
                for _ in 0..body.count()? {
                    entries.push(body.string()?);
                    if body.bool()? {
                        ensure!(!known, "{name} sends contents the client has");
                        ensure!(matches!(body.nbt()?, Value::Compound(_)), "bad entry");
                    }
                }
                self.seen.registries.insert(name, entries);
            } else if id == tags {
                read_tags(&mut body).context("configuration tags")?;
                body.done()?;
                break;
            } else {
                bail!("unexpected configuration packet {id}");
            }
            body.done().context("registry data")?;
        }
        let id = table.clientbound(Out::ConfigFinish)?;
        self.expect(server, id, |_| Ok(()))?;
        for required in [
            "minecraft:dimension_type",
            "minecraft:worldgen/biome",
            "minecraft:damage_type",
        ] {
            ensure!(
                self.seen.registries.contains_key(required),
                "no {required} registry"
            );
        }
        self.send(serverbound(In::ConfigFinish), |_| Ok(()))
    }

    /// Reads a play packet and tells what it says, in the same words for every
    /// release.
    fn describe(&mut self, packet: Out, body: &mut Body) -> Result<String> {
        let protocol = self.protocol;
        Ok(match packet {
            Out::Login => self.join(body)?,
            Out::Respawn => self.respawn(body)?,
            Out::Position => {
                let teleport = if protocol >= V1_21_2 {
                    Some(body.var()?)
                } else {
                    None
                };
                let [x, y, z] = body.xyz()?;
                if protocol >= V1_21_2 {
                    ensure!(body.xyz()? == [0.0; 3], "unexpected movement");
                }
                let (yaw, pitch) = (body.f32()?, body.f32()?);
                let (flags, teleport) = match teleport {
                    Some(teleport) => (body.i32()?, teleport),
                    None => (i32::from(body.u8()?), body.var()?),
                };
                if (V1_17..V1_19_4).contains(&protocol) {
                    ensure!(!body.bool()?, "dismounted");
                }
                ensure!(flags & !0x1f == 0, "position flags {flags}");
                self.teleports.push(teleport);
                format!("position {x} {y} {z} {yaw} {pitch} flags {flags} #{teleport}")
            }
            Out::SpawnPosition => {
                if protocol >= V1_21_9 {
                    ensure!(body.string()? == "minecraft:overworld", "dimension");
                }
                let [x, y, z] = self.position(body)?;
                if protocol >= V1_17 {
                    body.f32()?;
                }
                if protocol >= V1_21_9 {
                    body.f32()?;
                }
                format!("spawnpoint {x} {y} {z}")
            }
            Out::Health => {
                let (health, food) = (body.f32()?, body.var()?);
                format!("health {health} {food} {}", body.f32()?)
            }
            Out::Abilities => {
                let flags = body.u8()?;
                format!("abilities {flags} {} {}", body.f32()?, body.f32()?)
            }
            // A VarInt since 1.21.4, which is one byte for any slot.
            Out::HeldSlot => format!("held {}", body.u8()?),
            Out::GameEvent => format!("event {} {}", body.u8()?, body.f32()?),
            Out::Chat => {
                let text = plain(&body.string()?)?;
                let kind = match body.i8()? {
                    1 => "say",
                    2 => "bar",
                    other => bail!("chat position {other}"),
                };
                if protocol >= V1_16 {
                    body.uuid()?;
                }
                format!("{kind} {text}")
            }
            Out::SystemChat => {
                let text = self.text(body)?;
                let bar = if protocol < V1_19_1 {
                    let index = body.var()?;
                    let system = self.seen.index("minecraft:chat_type", "minecraft:system");
                    let bar = self
                        .seen
                        .index("minecraft:chat_type", "minecraft:game_info");
                    ensure!(
                        Some(index) == system || Some(index) == bar,
                        "chat type {index} is not in the registry"
                    );
                    Some(index) == bar
                } else {
                    body.bool()?
                };
                format!("{} {text}", if bar { "bar" } else { "say" })
            }
            Out::ActionBar => format!("bar {}", self.text(body)?),
            Out::Disconnect => format!("kicked {}", self.text(body)?),
            Out::KeepAlive if protocol < V1_12_2 => format!("ping {}", body.var()?),
            Out::KeepAlive => format!("ping {}", body.i64()?),
            Out::Chunk => {
                self.chunk(body)?;
                "chunk".into()
            }
            Out::Light => {
                body.var()?;
                body.var()?;
                if (V1_16..V1_20).contains(&protocol) {
                    body.bool()?; // Trust edges.
                }
                self.light(body)?;
                self.seen.lights += 1;
                "light".into()
            }
            Out::UnloadChunk => {
                let (first, second) = (body.i32()?, body.i32()?);
                let (x, z) = if protocol >= V1_20_2 {
                    (second, first)
                } else {
                    (first, second)
                };
                format!("unload {x} {z}")
            }
            Out::Acknowledge => format!("acknowledge {}", body.var()?),
            Out::Attributes => self.attributes(body)?,
            Out::Block => {
                let [x, y, z] = self.position(body)?;
                format!("block {x} {y} {z} {}", body.var()?)
            }
            Out::Blocks => self.blocks(body)?,
            Out::Sound => {
                if protocol >= V1_19_3 {
                    ensure!(body.var()? == 0, "a sound by number");
                }
                let name = body.string()?;
                if protocol >= V1_19_3 {
                    ensure!(!body.bool()?, "a fixed range");
                }
                let category = body.var()?;
                let [x, y, z] = [body.i32()?, body.i32()?, body.i32()?];
                let volume = body.f32()?;
                let pitch = if protocol < V1_10 {
                    f32::from(body.u8()?) / 63.0
                } else {
                    body.f32()?
                };
                if protocol >= V1_19 {
                    body.i64()?; // Seed.
                }
                format!("sound {name} {category} {x} {y} {z} {volume} {pitch}")
            }
            Out::Collect => {
                let (item, collector) = (body.var()?, body.var()?);
                let count = if protocol >= V1_11 { body.var()? } else { 16 };
                format!("collect {item} {collector} x{count}")
            }
            Out::WorldEvent => {
                let event = body.i32()?;
                let [x, y, z] = self.position(body)?;
                let data = body.i32()?;
                format!("event {event} {x} {y} {z} {data} {}", body.bool()?)
            }
            Out::WindowItems => {
                let window = body.u8()?;
                let count = if protocol >= V1_17_1 {
                    body.var()?; // Revision.
                    body.var()?
                } else {
                    body.i16()?.into()
                };
                let mut items = Vec::new();
                for slot in 0..count {
                    let item = self.slot(body)?;
                    if item != "empty" {
                        items.push(format!("{slot}={item}"));
                    }
                }
                let cursor = if protocol >= V1_17_1 {
                    format!(" cursor {}", self.slot(body)?)
                } else {
                    String::new()
                };
                format!("contents {window}/{count} [{}]{cursor}", items.join(", "))
            }
            Out::SetSlot => {
                let window = body.i8()?;
                if protocol >= V1_17_1 {
                    body.var()?;
                }
                let slot = body.i16()?;
                format!("slot {window}/{slot} {}", self.slot(body)?)
            }
            Out::SetCursor => format!("slot -1/-1 {}", self.slot(body)?),
            Out::OpenWindow if protocol < V1_14 => {
                let window = body.u8()?;
                ensure!(body.string()? == "minecraft:container", "window kind");
                let title = self.text(body)?;
                format!("open {window} {title} x{}", body.u8()?)
            }
            Out::OpenWindow => {
                let window = body.var()?;
                let size = (body.var()? + 1) * 9;
                format!("open {window} {} x{size}", self.text(body)?)
            }
            Out::CloseWindow => format!("close {}", body.u8()?),
            Out::Transaction => {
                let (window, action) = (body.u8()?, body.i16()?);
                format!("transaction {window} {action} {}", body.bool()?)
            }
            Out::Objective => {
                let name = body.string()?;
                let mode = body.u8()?;
                if mode == 1 {
                    return Ok(format!("objective {name} removed"));
                }
                let title = if protocol < V1_13 {
                    let title = body.string()?;
                    ensure!(body.string()? == "integer", "objective kind");
                    title
                } else {
                    let title = self.text(body)?;
                    ensure!(body.var()? == 0, "objective kind");
                    title
                };
                let mut blank = "";
                if protocol >= V1_20_3 && body.bool()? {
                    ensure!(body.var()? == 0, "number format");
                    blank = " blank";
                }
                format!("objective {name} {mode} {title}{blank}")
            }
            Out::DisplayObjective => {
                // A VarInt since 1.20.2, which is one byte for any position.
                let position = body.u8()?;
                format!("display {position} {}", body.string()?)
            }
            Out::Score if protocol < V1_20_3 => {
                let entry = body.string()?;
                let action = body.u8()?;
                let objective = body.string()?;
                match action {
                    0 => format!("score {entry} {objective} {}", body.var()?),
                    1 => format!("unscore {entry} {objective}"),
                    other => bail!("score action {other}"),
                }
            }
            Out::Score => {
                let (entry, objective) = (body.string()?, body.string()?);
                let score = body.var()?;
                ensure!(!body.bool()?, "display name");
                ensure!(!body.bool()?, "number format");
                format!("score {entry} {objective} {score}")
            }
            Out::ResetScore => {
                let entry = body.string()?;
                ensure!(body.bool()?, "every score reset");
                format!("unscore {entry} {}", body.string()?)
            }
            Out::SpawnEntity => {
                let id = body.var()?;
                body.uuid()?;
                let kind = if protocol < V1_14 {
                    body.u8()?.into()
                } else {
                    body.var()?
                };
                let position = body.xyz()?;
                if protocol >= V1_21_9 {
                    lp_vector(body)?;
                }
                body.take(2)?; // Pitch and yaw.
                if protocol >= V1_19 {
                    body.u8()?; // Head.
                    body.var()?;
                } else {
                    body.i32()?;
                }
                if protocol < V1_21_9 {
                    body.take(6)?; // Velocity.
                }
                self.spawned(id, kind, position)?
            }
            Out::SpawnMob => {
                let id = body.var()?;
                body.uuid()?;
                let kind = if protocol < V1_11 {
                    body.u8()?.into()
                } else {
                    body.var()?
                };
                let position = body.xyz()?;
                body.take(9)?; // Three angles and the velocity.
                if protocol < V1_15 {
                    ensure!(body.u8()? == 255, "metadata");
                }
                self.spawned(id, kind, position)?
            }
            Out::SpawnPlayer => {
                let id = body.var()?;
                body.uuid()?;
                let [x, y, z] = body.xyz()?;
                body.take(2)?;
                if protocol < V1_15 {
                    ensure!(body.u8()? == 255, "metadata");
                }
                format!("spawn {id} player {x} {y} {z}")
            }
            Out::Metadata => self.metadata(body)?,
            Out::Equipment => {
                let id = body.var()?;
                let mut worn = Vec::new();
                loop {
                    let slot = body.u8()?;
                    worn.push(format!("{}={}", slot & 0x7f, self.slot(body)?));
                    if protocol < V1_16 || slot & 0x80 == 0 {
                        break;
                    }
                }
                format!("equip {id} {}", worn.join(", "))
            }
            Out::Move | Out::MoveLook => {
                let id = body.var()?;
                if protocol >= V26_3 {
                    ensure!(body.var()? <= 1, "movement flags");
                }
                let delta = [body.i16()?, body.i16()?, body.i16()?];
                let turn = if packet == Out::MoveLook {
                    format!(" turn {} {}", body.u8()?, body.u8()?)
                } else {
                    String::new()
                };
                if protocol < V26_3 {
                    ensure!(body.bool()? || self.lenient, "not on the ground");
                }
                format!("move {id} {delta:?}{turn}")
            }
            Out::Look => {
                let id = body.var()?;
                if protocol >= V26_3 {
                    ensure!(body.bool()? || self.lenient, "not on the ground");
                }
                let turn = format!("{} {}", body.u8()?, body.u8()?);
                if protocol < V26_3 {
                    ensure!(body.bool()? || self.lenient, "not on the ground");
                }
                format!("look {id} {turn}")
            }
            Out::Teleport | Out::PositionSync => {
                let id = body.var()?;
                if packet == Out::PositionSync && protocol >= V26_3 {
                    ensure!(body.var()? == 0, "path kind");
                }
                let [x, y, z] = body.xyz()?;
                let (yaw, pitch) = if packet == Out::Teleport {
                    let angle = |byte: u8| f32::from(byte) * 360.0 / 256.0;
                    (angle(body.u8()?), angle(body.u8()?))
                } else {
                    if protocol < V26_3 {
                        ensure!(body.xyz()? == [0.0; 3], "unexpected movement");
                    }
                    (body.f32()?, body.f32()?)
                };
                if protocol >= V26_4 {
                    ensure!(body.f32()? == yaw, "head turned away");
                }
                ensure!(body.bool()? || self.lenient, "not on the ground");
                format!("teleport {id} {x} {y} {z} {yaw} {pitch}")
            }
            Out::HeadYaw => format!("head {} {}", body.var()?, body.u8()?),
            Out::Velocity => {
                let id = body.var()?;
                let velocity = if protocol >= V1_21_9 {
                    lp_vector(body)?
                } else {
                    [body.i16()?, body.i16()?, body.i16()?].map(f64::from)
                };
                // The packed form is only close.
                let [x, y, z] = velocity.map(|part| (part / 10.0).round() as i32 * 10);
                format!("velocity {id} {x} {y} {z}")
            }
            Out::Animation => {
                let id = body.var()?;
                let kind = match body.u8()? {
                    0 if protocol < V26_3 => "swing",
                    4 if protocol < V26_3 => "crit",
                    1 if protocol >= V26_3 => "crit",
                    other => bail!("animation {other}"),
                };
                format!("animation {id} {kind}")
            }
            Out::Swing => {
                let id = body.var()?;
                ensure!(body.var()? == 0, "swinging hand");
                body.var()?;
                body.var()?;
                format!("animation {id} swing")
            }
            Out::Status => format!("status {} {}", body.i32()?, body.u8()?),
            Out::Damage => {
                let id = body.var()?;
                let kind = body.var()?;
                let player = self
                    .seen
                    .index("minecraft:damage_type", "minecraft:player_attack");
                ensure!(Some(kind) == player, "damage type {kind}, not {player:?}");
                let (cause, direct) = (body.var()?, body.var()?);
                ensure!(!body.bool()?, "damage position");
                ensure!(cause == direct, "indirect damage");
                format!("status {id} 2")
            }
            Out::HurtAnimation => format!("tilt {} {}", body.var()?, body.f32()?),
            Out::Destroy if protocol == V1_17 => format!("destroy [{}]", body.var()?),
            Out::Destroy => {
                let ids = (0..body.count()?)
                    .map(|_| body.var())
                    .collect::<Result<Vec<_>>>()?;
                format!("destroy {ids:?}")
            }
            Out::PlayerInfo => self.player_info(body)?,
            Out::PlayerRemove => {
                let count = body.count()?;
                for _ in 0..count {
                    body.uuid()?;
                }
                format!("unlisted {count}")
            }
            Out::Commands => self.commands(body)?,
            Out::Suggestions if protocol >= V1_13 => {
                let (id, start, length) = (body.var()?, body.var()?, body.var()?);
                let matches = (0..body.count()?)
                    .map(|_| {
                        let word = body.string()?;
                        ensure!(!body.bool()?, "no explanation is sent");
                        Ok(word)
                    })
                    .collect::<Result<Vec<_>>>()?;
                format!("suggestions {id} {start} {length} {matches:?}")
            }
            Out::Suggestions => {
                let matches = (0..body.count()?)
                    .map(|_| body.string())
                    .collect::<Result<Vec<_>>>()?;
                format!("suggestions {matches:?}")
            }
            Out::Payload => {
                let channel = body.string()?;
                let old = protocol < V1_13;
                ensure!(channel == if old { "MC|Brand" } else { "minecraft:brand" });
                format!("brand {}", body.string()?)
            }
            Out::ViewPosition => format!("view {} {}", body.var()?, body.var()?),
            Out::ViewDistance => format!("view distance {}", body.var()?),
            Out::SimulationDistance => format!("simulation distance {}", body.var()?),
            Out::Tags => {
                if protocol < V1_17 {
                    read_old_tags(protocol, body)?;
                } else {
                    read_tags(body)?;
                }
                "tags".into()
            }
            Out::ConfigRegistry
            | Out::ConfigFeatures
            | Out::ConfigTags
            | Out::ConfigFinish
            | Out::ConfigPacks
            | Out::ConfigPayload => bail!("configuration packet during play"),
            other => extra::describe(protocol, other, body)?,
        })
    }

    fn text(&self, body: &mut Body) -> Result<String> {
        if self.protocol < V1_20_3 {
            return plain(&body.string()?);
        }
        flat(&body.nbt()?)
    }

    fn position(&self, body: &mut Body) -> Result<[i64; 3]> {
        let packed = body.i64()?;
        Ok(if self.protocol < V1_14 {
            [packed >> 38, packed << 26 >> 52, packed << 38 >> 38]
        } else {
            [packed >> 38, packed << 52 >> 52, packed << 26 >> 38]
        })
    }

    /// Reads the components of gear and potions, which must use up exactly
    /// their own bytes.
    fn component(&self, component: i32, body: &mut Body) -> Result<()> {
        let protocol = self.protocol;
        let is = |known| component == since(known, protocol);
        // Until 1.21.4 each component says itself whether it is shown.
        let shown = |body: &mut Body| match protocol < 770 {
            true => body.bool().map(drop),
            false => Ok(()),
        };
        if is(known::ENCHANTED) {
            for _ in 0..body.count()? {
                body.var()?;
                let level = body.var()?;
                ensure!((1..=255).contains(&level), "enchantment level {level}");
            }
            shown(body)
        } else if is(known::GLINT) {
            body.bool().map(drop)
        } else if is(known::DYED) {
            let color = body.i32()?;
            ensure!((0..=0xFF_FFFF).contains(&color), "dyed {color}");
            shown(body)
        } else if is(known::UNBREAKABLE) {
            shown(body)
        } else if is(known::MODIFIERS) {
            ensure!(body.count()? == 0, "attribute modifiers");
            shown(body)
        } else if is(known::TOOLTIP) {
            if protocol < 770 {
                return Ok(());
            }
            if protocol >= 778 {
                body.bool()?;
            }
            ensure!(!body.bool()?, "the whole tooltip is hidden");
            for _ in 0..body.count()? {
                body.var()?;
            }
            Ok(())
        } else if is(known::POTION) {
            if body.bool()? {
                body.var()?;
            }
            if body.bool()? {
                body.i32()?;
            }
            for _ in 0..body.count()? {
                for _ in 0..3 {
                    body.var()?;
                }
                for _ in 0..3 {
                    body.bool()?;
                }
                ensure!(!body.bool()?, "an effect under an effect");
            }
            ensure!(protocol < 768 || !body.bool()?, "a potion's own name");
            Ok(())
        } else {
            bail!("item component {component}")
        }
    }

    fn slot(&self, body: &mut Body) -> Result<String> {
        let protocol = self.protocol;
        if protocol >= V1_20_5 {
            let count = body.var()?;
            if count == 0 {
                return Ok("empty".into());
            }
            let id = body.var()?;
            let added = body.var()?;
            ensure!(body.var()? == 0, "removed components");
            let (mut name, mut lore) = (String::new(), Vec::new());
            for _ in 0..added {
                let component = body.var()?;
                if component == since(known::NAME, protocol) {
                    name = self.text(body)?;
                } else if component == since(known::LORE, protocol) {
                    for _ in 0..body.count()? {
                        lore.push(self.text(body)?);
                    }
                } else {
                    self.component(component, body)?;
                }
            }
            return Ok(item(id, 0, count, &name, &lore));
        }
        let (id, count, damage) = if protocol < V1_13_2 {
            let id = body.i16()?;
            if id == -1 {
                return Ok("empty".into());
            }
            let count = body.i8()?;
            let damage = if protocol < V1_13 { body.i16()? } else { 0 };
            (id.into(), count, damage)
        } else {
            if !body.bool()? {
                return Ok("empty".into());
            }
            (body.var()?, body.i8()?, 0)
        };
        let data = if protocol < V1_20_2 {
            body.named_nbt()?
        } else {
            match body.nbt()? {
                Value::Compound(data) => data,
                other => bail!("item data is {other:?}"),
            }
        };
        let (mut name, mut lore) = (String::new(), Vec::new());
        if let Some(Value::Compound(display)) = data.get("display") {
            // Names became JSON in 1.13, and lore in 1.14.
            if let Some(Value::String(value)) = display.get("Name") {
                name = if protocol < V1_13 {
                    value.clone()
                } else {
                    plain(value)?
                };
            }
            if let Some(Value::List(List::String(lines))) = display.get("Lore") {
                for line in lines {
                    lore.push(if protocol < V1_14 {
                        ensure!(!line.starts_with('{'), "lore is JSON: {line}");
                        line.clone()
                    } else {
                        plain(line)?
                    });
                }
            }
        }
        Ok(item(id, damage, count.into(), &name, &lore))
    }

    fn join(&mut self, body: &mut Body) -> Result<String> {
        let protocol = self.protocol;
        let id = body.i32()?;
        // The official client crashes on it: "Tried to access entity ID before ID
        // assignment".
        ensure!(protocol < V26_2 || id != 0, "the player has entity ID 0");
        self.own = id;
        let mode;
        if protocol < V1_16 {
            mode = body.u8()?;
            if protocol < V1_9_1 {
                ensure!(body.i8()? == 0, "dimension");
            } else {
                ensure!(body.i32()? == 0, "dimension");
            }
            if protocol < V1_14 {
                body.u8()?; // Difficulty.
            }
            if protocol >= V1_15 {
                body.i64()?; // Seed.
            }
            body.u8()?; // Player limit.
            ensure!(body.string()? == "flat", "level type");
            if protocol >= V1_14 {
                body.var()?; // View distance.
            }
            body.bool()?; // Reduced debug info.
            if protocol >= V1_15 {
                body.bool()?; // Respawn screen.
            }
        } else if protocol < V1_20_2 {
            if protocol >= V1_16_2 {
                body.bool()?; // Hardcore.
            }
            mode = body.u8()?;
            body.i8()?; // Previous game mode.
            for _ in 0..body.count()? {
                body.string()?;
            }
            let codec = body.named_nbt()?;
            self.seen.codec(&codec)?;
            if (V1_16_2..V1_19).contains(&protocol) {
                body.named_nbt()?; // The dimension's properties.
            } else {
                ensure!(body.string()? == "minecraft:overworld", "dimension");
            }
            ensure!(body.string()? == "minecraft:overworld", "world");
            body.i64()?;
            if protocol < V1_16_2 {
                body.u8()?;
            } else {
                body.var()?;
            }
            body.var()?; // View distance.
            if protocol >= V1_18 {
                body.var()?; // Simulation distance.
            }
            body.bool()?;
            body.bool()?;
            body.bool()?; // Debug world.
            body.bool()?; // Flat.
            if protocol >= V1_19 {
                ensure!(!body.bool()?, "death location");
            }
        } else {
            body.bool()?; // Hardcore.
            for _ in 0..body.count()? {
                body.string()?;
            }
            body.var()?; // Player limit.
            body.var()?; // View distance.
            body.var()?; // Simulation distance.
            body.bool()?;
            body.bool()?;
            body.bool()?; // Limited crafting.
            mode = self.spawn_info(body)?;
            if protocol >= V26_2 {
                ensure!(!body.bool()?, "offline server claims to be online");
            }
            if protocol >= V1_20_5 {
                ensure!(!body.bool()?, "secure chat enforced");
            }
        }
        Ok(format!("login {id} mode {mode}"))
    }

    /// The part that joining and respawning share since 1.20.2. Returns the
    /// game mode.
    fn spawn_info(&self, body: &mut Body) -> Result<u8> {
        let protocol = self.protocol;
        if protocol < V1_20_5 {
            ensure!(body.string()? == "minecraft:overworld", "dimension type");
        } else {
            let kind = body.var()?;
            let overworld = self
                .seen
                .index("minecraft:dimension_type", "minecraft:overworld");
            ensure!(
                Some(kind) == overworld,
                "dimension type {kind}, not {overworld:?}"
            );
        }
        ensure!(body.string()? == "minecraft:overworld", "world");
        if protocol < V26_4 {
            body.i64()?; // Seed.
        }
        let mode = body.u8()?;
        // Since 26.3 the previous mode is optional instead of -1.
        if protocol >= V26_3 {
            ensure!(body.var()? <= 4, "previous game mode");
        } else {
            body.i8()?;
        }
        if protocol < V26_4 {
            ensure!(!body.bool()?, "debug world");
        }
        body.bool()?; // Flat.
        ensure!(!body.bool()?, "death location");
        body.var()?; // Portal cooldown.
        if protocol >= V1_21_2 {
            ensure!(body.var()? == 63, "sea level");
        }
        Ok(mode)
    }

    fn respawn(&self, body: &mut Body) -> Result<String> {
        let protocol = self.protocol;
        let mode;
        let mut keep = None;
        if protocol < V1_16 {
            ensure!(body.i32()? == 0, "dimension");
            if protocol >= V1_15 {
                body.i64()?;
            }
            if protocol < V1_14 {
                body.u8()?; // Difficulty.
            }
            mode = body.u8()?;
            ensure!(body.string()? == "flat", "level type");
        } else if protocol < V1_20_2 {
            if (V1_16_2..V1_19).contains(&protocol) {
                body.named_nbt()?;
            } else {
                ensure!(body.string()? == "minecraft:overworld", "dimension");
            }
            ensure!(body.string()? == "minecraft:overworld", "world");
            body.i64()?;
            mode = body.u8()?;
            body.i8()?;
            body.bool()?; // Debug world.
            body.bool()?; // Flat.
            keep = Some(body.u8()?);
            if protocol >= V1_19 {
                ensure!(!body.bool()?, "death location");
            }
        } else {
            mode = self.spawn_info(body)?;
            keep = Some(body.u8()?);
        }
        Ok(match keep {
            Some(keep) => format!("respawn mode {mode} keep {keep}"),
            None => format!("respawn mode {mode}"),
        })
    }

    fn light(&self, body: &mut Body) -> Result<()> {
        let protocol = self.protocol;
        // Sky, block, empty sky and empty block masks.
        let mut masks = [0u64; 4];
        for mask in &mut masks {
            if protocol < V1_17 {
                *mask = u64::try_from(body.var()?)?;
            } else if protocol < V26_3 {
                let words = body.count()?;
                ensure!(words <= 1, "light mask of {words} words");
                if words == 1 {
                    *mask = body.i64()? as u64;
                }
            } else {
                let bytes = body.count()?;
                ensure!(bytes <= 8, "light mask of {bytes} bytes");
                for (index, byte) in body.take(bytes)?.iter().enumerate() {
                    *mask |= u64::from(*byte) << (8 * index);
                }
            }
        }
        let sections = if protocol < V1_18 { 18 } else { 26 };
        let all = (1u64 << sections) - 1;
        ensure!(masks == [all, 0, 0, all], "light masks {masks:x?}");
        if protocol >= V1_17 {
            ensure!(body.count()? == sections, "sky light arrays");
        }
        for _ in 0..sections {
            ensure!(body.count()? == 2048, "light array length");
            body.take(2048)?;
        }
        if protocol >= V1_17 {
            ensure!(body.var()? == 0, "block light arrays");
        }
        Ok(())
    }

    /// One paletted container of 1.18 and later, or a section's blocks before.
    fn container(&self, body: &mut Body, entries: usize) -> Result<BTreeSet<i32>> {
        let protocol = self.protocol;
        let bits = usize::from(body.u8()?);
        if bits == 0 {
            ensure!(protocol >= V1_18, "single value before 1.18");
            let value = body.var()?;
            if protocol < V1_21_5 {
                ensure!(body.var()? == 0, "data after a single value");
            }
            return Ok([value].into());
        }
        ensure!(bits <= 8, "{bits} bits per block");
        let palette = (0..body.count()?)
            .map(|_| body.var())
            .collect::<Result<Vec<_>>>()?;
        // Values may start in one word and end in the next before 1.16.
        let words = if protocol < V1_16 {
            (entries * bits).div_ceil(64)
        } else {
            entries.div_ceil(64 / bits)
        };
        // 1.21.5 stopped sending the length of the data.
        if protocol < V1_21_5 {
            let sent = body.count()?;
            ensure!(sent == words, "{sent} words instead of {words}");
        }
        let data = (0..words)
            .map(|_| body.i64().map(|word| word as u64))
            .collect::<Result<Vec<_>>>()?;
        let mut used = BTreeSet::new();
        for index in 0..entries {
            let (word, shift) = if protocol < V1_16 {
                (index * bits / 64, index * bits % 64)
            } else {
                (index / (64 / bits), index % (64 / bits) * bits)
            };
            let mut value = data[word] >> shift;
            if shift + bits > 64 {
                value |= data[word + 1] << (64 - shift);
            }
            let value = (value & ((1 << bits) - 1)) as usize;
            used.insert(*palette.get(value).context("block outside its palette")?);
        }
        Ok(used)
    }

    fn chunk(&mut self, body: &mut Body) -> Result<()> {
        let protocol = self.protocol;
        body.i32()?;
        body.i32()?;
        self.seen.chunks += 1;
        if protocol >= V1_18 {
            return self.tall_chunk(body);
        }
        let mask = if protocol < V1_17 {
            ensure!(body.bool()?, "not a whole chunk");
            if (V1_16..V1_16_2).contains(&protocol) {
                body.bool()?; // Forget old data.
            }
            u64::try_from(body.var()?)?
        } else {
            ensure!(body.count()? == 1, "section mask");
            body.i64()? as u64
        };
        ensure!(mask >> 16 == 0, "too many sections");
        if protocol >= V1_14 {
            body.named_nbt()?; // Heightmaps.
        }
        if protocol >= V1_16_2 {
            let count = body.count()?;
            ensure!(count == 1024, "{count} biomes");
            for _ in 0..count {
                self.seen.biomes.insert(body.var()?);
            }
        } else if protocol >= V1_15 {
            for _ in 0..1024 {
                self.seen.biomes.insert(body.i32()?);
            }
        }
        let length = body.count()?;
        let mut data = Body(body.take(length)?);
        for _ in 0..mask.count_ones() {
            if protocol >= V1_14 {
                data.i16()?; // Block count.
            }
            let states = self.container(&mut data, 4096)?;
            self.seen.states.extend(states);
            if protocol < V1_14 {
                data.take(4096)?; // Block light and sky light.
            }
        }
        if protocol < V1_13 {
            for biome in data.take(256)? {
                self.seen.biomes.insert((*biome).into());
            }
        } else if protocol < V1_15 {
            for _ in 0..256 {
                self.seen.biomes.insert(data.i32()?);
            }
        }
        data.done().context("chunk data")?;
        if protocol >= V1_9_3 {
            for _ in 0..body.count()? {
                let bed = body.named_nbt()?;
                ensure!(
                    bed.get("id") == Some(&Value::String("minecraft:bed".into())),
                    "block entity {bed:?}"
                );
                match (bed.get("x"), bed.get("z")) {
                    (Some(Value::Int(x)), Some(Value::Int(z))) => self.seen.beds.push((*x, *z)),
                    _ => bail!("bed without a position"),
                }
            }
        }
        Ok(())
    }

    fn tall_chunk(&mut self, body: &mut Body) -> Result<()> {
        let protocol = self.protocol;
        if protocol >= V1_21_5 {
            for _ in 0..body.count()? {
                body.var()?;
                let words = body.count()?;
                body.take(words * 8)?;
            }
        } else if protocol >= V1_20_2 {
            ensure!(matches!(body.nbt()?, Value::Compound(_)), "heightmaps");
        } else {
            body.named_nbt()?;
        }
        let length = body.count()?;
        let mut data = Body(body.take(length)?);
        for _ in 0..24 {
            data.i16()?; // Block count.
            if protocol >= V26_1 {
                data.i16()?; // Fluid count.
            }
            let states = self.container(&mut data, 4096)?;
            self.seen.states.extend(states);
            let biomes = self.container(&mut data, 64)?;
            self.seen.biomes.extend(biomes);
        }
        data.done().context("chunk data")?;
        for _ in 0..body.count()? {
            let packed = body.u8()?;
            body.i16()?; // Height.
            let kind = body.var()?;
            // Chests and ender chests, which have had these numbers all along.
            let chest = kind == 1 || kind == 3;
            ensure!(
                chest || kind == since(known::BED, protocol),
                "block entity {kind}"
            );
            if protocol >= V1_20_2 {
                body.nbt()?;
            } else {
                body.named_nbt()?;
            }
            if !chest {
                let place = ((packed >> 4).into(), (packed & 15).into());
                self.seen.beds.push(place);
            }
        }
        if protocol < V1_20 {
            body.bool()?; // Trust edges.
        }
        self.light(body)
    }

    fn attributes(&self, body: &mut Body) -> Result<String> {
        let protocol = self.protocol;
        let id = body.var()?;
        let count = if protocol < V1_17 {
            body.i32()?
        } else {
            body.var()?
        };
        let mut found = Vec::new();
        for _ in 0..count {
            let name = if protocol >= V1_20_5 {
                let kind = body.var()?;
                [
                    ("attack_speed", known::HASTE),
                    ("movement_speed", known::SPEED),
                    ("max_health", known::HEALTH),
                    ("armor", known::ARMOR),
                    ("mining_efficiency", known::MINING),
                ]
                .into_iter()
                .find(|(_, ids)| since(ids, protocol) == kind)
                .with_context(|| format!("attribute {kind}"))?
                .0
                .to_owned()
            } else {
                let name = body.string()?;
                let short = if protocol < V1_16 {
                    name.strip_prefix("generic.")
                } else {
                    name.strip_prefix("minecraft:generic.")
                };
                match short.with_context(|| format!("attribute {name}"))? {
                    "attackSpeed" => "attack_speed".into(),
                    "movementSpeed" => "movement_speed".into(),
                    "maxHealth" => "max_health".into(),
                    other => other.into(),
                }
            };
            let mut line = format!("{name}={}", body.f64()?);
            for _ in 0..body.count()? {
                if protocol >= V1_21 {
                    ensure!(body.string()?.starts_with("rustbed:"), "modifier name");
                } else {
                    body.uuid()?;
                }
                line += &format!("+{}/{}", body.f64()?, body.u8()?);
            }
            found.push(line);
        }
        Ok(match &found[..] {
            [only] if only.starts_with("attack_speed=") && !only.contains('+') => {
                format!("attack speed {id} {}", &only["attack_speed=".len()..])
            }
            _ => format!("attributes {id} {found:?}"),
        })
    }

    fn blocks(&self, body: &mut Body) -> Result<String> {
        let protocol = self.protocol;
        let mut changes = Vec::new();
        if protocol < V1_16_2 {
            let (x, z) = (body.i32()?, body.i32()?);
            for _ in 0..body.count()? {
                let (column, y) = (body.u8()?, body.u8()?);
                changes.push(format!(
                    "{} {y} {} {}",
                    x * 16 + i32::from(column >> 4),
                    z * 16 + i32::from(column & 15),
                    body.var()?
                ));
            }
        } else {
            let section = body.i64()?;
            let (x, y, z) = (section >> 42, section << 44 >> 44, section << 22 >> 42);
            if protocol < V1_20 {
                body.bool()?; // Trust edges.
            }
            for _ in 0..body.count()? {
                let record = body.get::<valence::protocol::VarLong>()?.0;
                changes.push(format!(
                    "{} {} {} {}",
                    x * 16 + (record >> 8 & 15),
                    y * 16 + (record & 15),
                    z * 16 + (record >> 4 & 15),
                    record >> 12
                ));
            }
        }
        Ok(format!("blocks {}", changes.join(", ")))
    }

    fn spawned(&self, id: i32, kind: i32, [x, y, z]: [f64; 3]) -> Result<String> {
        let protocol = self.protocol;
        let name = if kind == since(known::DROP, protocol) {
            "item"
        } else if kind == since(known::VILLAGER, protocol) {
            "villager"
        } else if protocol >= V1_20_2 && kind == since(known::PLAYER, protocol) {
            "player"
        } else {
            return Ok(format!("spawn {id} #{kind} {x} {y} {z}"));
        };
        Ok(format!("spawn {id} {name} {x} {y} {z}"))
    }

    fn metadata(&self, body: &mut Body) -> Result<String> {
        let protocol = self.protocol;
        let id = body.var()?;
        // The first field of a living entity or item, then the player's skin
        // parts and main hand.
        let (first, skin, hand) = match protocol {
            ..V1_10 => (5, 12, 13),
            V1_10..V1_14 => (6, 13, 14),
            V1_14..V1_15 => (7, 15, 16),
            V1_15..V1_17 => (7, 16, 17),
            V1_17..V1_21_9 => (8, 17, 18),
            _ => (8, 16, 15),
        };
        let types = |old, middle, new| match protocol {
            ..V1_13 => old,
            V1_13..V1_19_3 => middle,
            _ => new,
        };
        let pose = match protocol {
            ..V1_19_3 => 18,
            V1_19_3 => 19,
            V1_19_4..V1_20_5 => 20,
            V1_20_5..V1_21_9 => 21,
            _ => 20,
        };
        let arm = match protocol {
            ..V1_21_11 => 0,
            V1_21_11 => 38,
            _ => 42,
        };
        let mut fields = Vec::new();
        loop {
            let index = body.u8()?;
            if index == 255 {
                break;
            }
            let kind = body.var()?;
            let value = if kind == 0 {
                body.u8()?.to_string()
            } else if kind == types(2, 2, 3) {
                body.f32()?.to_string()
            } else if kind == types(3, 5, 6) {
                if protocol < V1_13 {
                    body.string()?
                } else {
                    ensure!(body.bool()?, "missing name");
                    self.text(body)?
                }
            } else if kind == types(5, 6, 7) {
                self.slot(body)?
            } else if kind == types(6, 7, 8) {
                body.bool()?.to_string()
            } else if kind == 1 || kind == pose && protocol >= V1_14 {
                body.var()?.to_string()
            } else if kind == arm {
                body.u8()?.to_string()
            } else {
                bail!("metadata type {kind} at {index}");
            };
            // Name the fields, which move between releases.
            let field = match index {
                0 => "flags".into(),
                _ if index == skin => "skin".into(),
                _ if index == hand => "hand".into(),
                _ if index == first => "first".into(),
                _ if index == first + 1 => "second".into(),
                other => other.to_string(),
            };
            fields.push(format!("{field}={value}"));
        }
        Ok(format!("meta {id} [{}]", fields.join(", ")))
    }

    fn player_info(&self, body: &mut Body) -> Result<String> {
        let protocol = self.protocol;
        let mut lines = Vec::new();
        let profile = |body: &mut Body| -> Result<String> {
            let name = body.string()?;
            for _ in 0..body.count()? {
                body.string()?;
                body.string()?;
                if body.bool()? {
                    body.string()?;
                }
            }
            Ok(name)
        };
        if protocol < V1_19_3 {
            let action = body.var()?;
            for _ in 0..body.count()? {
                body.uuid()?;
                if action == 4 {
                    lines.push("unlisted 1".into());
                    continue;
                }
                if self.lenient && matches!(action, 1 | 2) {
                    body.var()?;
                    continue;
                }
                // A changed name in the tab list.
                if self.lenient && action == 3 {
                    if body.bool()? {
                        self.text(body)?;
                    }
                    continue;
                }
                ensure!(action == 0, "player list action {action}");
                let name = profile(body)?;
                let (mode, ping) = (body.var()?, body.var()?);
                if body.bool()? {
                    self.text(body)?;
                }
                if protocol >= V1_19 {
                    ensure!(!body.bool()?, "chat key");
                }
                lines.push(format!("listed {name} {mode} {ping}"));
            }
        } else {
            let actions = body.u8()?;
            ensure!(actions < 0x40, "unknown player list actions");
            for _ in 0..body.count()? {
                body.uuid()?;
                let mut name = String::new();
                if actions & 1 != 0 {
                    name = profile(body)?;
                }
                if actions & 2 != 0 {
                    ensure!(!body.bool()?, "chat session");
                }
                let mut mode = 0;
                if actions & 4 != 0 {
                    mode = body.var()?;
                }
                if actions & 8 != 0 {
                    body.bool()?; // Listed.
                }
                let mut ping = 0;
                if actions & 16 != 0 {
                    ping = body.var()?;
                }
                if actions & 32 != 0 && body.bool()? {
                    self.text(body)?;
                }
                lines.push(format!("listed {name} {mode} {ping}"));
            }
        }
        Ok(lines.join("; "))
    }

    fn commands(&self, body: &mut Body) -> Result<String> {
        let protocol = self.protocol;
        let count = body.count()?;
        let mut names = Vec::new();
        for _ in 0..count {
            let flags = body.u8()?;
            for _ in 0..body.count()? {
                ensure!((body.var()? as usize) < count, "child outside the tree");
            }
            ensure!(flags & !0x1f == 0, "node flags {flags}");
            if flags & 8 != 0 {
                ensure!((body.var()? as usize) < count, "redirect outside the tree");
            }
            match flags & 3 {
                0 => {}
                1 => names.push(body.string()?),
                2 => {
                    names.push(format!("<{}>", body.string()?));
                    if protocol < V1_19 {
                        ensure!(body.string()? == "brigadier:string", "parser");
                    } else {
                        let parser = body.var()?;
                        // `brigadier:string` is 5 until 26.4 split it into a
                        // word and all the rest of the line, by the server jar.
                        let known: &[i32] = if protocol < V26_4 { &[5] } else { &[62, 20] };
                        ensure!(known.contains(&parser), "parser {parser}, not {known:?}");
                    }
                    // Only `brigadier:string` says which kind of string it is.
                    if protocol < V26_4 {
                        // A single word, or all the rest of the line.
                        ensure!(matches!(body.var()?, 0 | 2), "not a string argument");
                    }
                    if flags & 0x10 != 0 {
                        if protocol < V26_4 {
                            ensure!(body.string()? == "minecraft:ask_server", "suggestions");
                        } else {
                            ensure!(body.var()? == 0, "suggestions");
                        }
                    }
                }
                _ => bail!("node flags {flags}"),
            }
        }
        ensure!((body.var()? as usize) < count, "root outside the tree");
        Ok(format!("commands {}", names.join(" ")))
    }

    fn next(&mut self, server: &mut Server) -> Result<(Out, String)> {
        let (id, data) = self.receive(server)?;
        self.read(id, &data)
    }

    fn read(&mut self, id: i32, data: &[u8]) -> Result<(Out, String)> {
        let table = self.table;
        let packet = ALL_OUT
            .iter()
            .copied()
            .filter(|packet| !format!("{packet:?}").starts_with("Config"))
            .find(|packet| table.clientbound[*packet as usize] == id)
            .ok_or_else(|| anyhow!("unknown play packet {id}"))?;
        // These IDs are known from elsewhere too.
        let independent = match packet {
            Out::Login => Some(known::LOGIN),
            Out::Chunk => Some(known::CHUNK),
            Out::WindowItems => Some(known::CONTENTS),
            Out::KeepAlive => Some(known::PING),
            Out::Disconnect => Some(known::KICK),
            _ => None,
        };
        if let Some(ids) = independent {
            let expected = since(ids, self.protocol);
            ensure!(id == expected, "{packet:?} has ID {id}, not {expected}");
        }
        let mut body = Body(data);
        let said = self
            .describe(packet, &mut body)
            .and_then(|said| body.done().map(|()| said))
            .with_context(|| format!("{packet:?}"))?;
        Ok((packet, said))
    }

    /// Everything that arrives up to a marker the game sends now.
    fn flush(&mut self, server: &mut Server, player: Entity) -> Result<Vec<String>> {
        server.send(
            player,
            &GameMessageS2c {
                chat: Cow::Owned(DONE.into_text()),
                overlay: false,
            },
        )?;
        let mut said = Vec::new();
        loop {
            let (_, line) = self.next(server)?;
            if line == format!("say {DONE}") {
                return Ok(said);
            }
            said.push(line);
        }
    }
}

/// The 1.21.9 form of a velocity, back in the units of the game.
fn lp_vector(body: &mut Body) -> Result<[f64; 3]> {
    let first = u64::from(body.u8()?);
    if first == 0 {
        return Ok([0.0; 3]);
    }
    let second = u64::from(body.u8()?);
    let high = u64::from(body.get::<u32>()?);
    let packed = first | second << 8 | high << 16;
    let mut scale = packed & 3;
    if packed & 4 != 0 {
        scale |= (body.var()? as u64) << 2;
    }
    Ok([0, 1, 2].map(|axis| {
        let raw = (packed >> (3 + axis * 15) & 0x7fff) as f64;
        (raw / 16383.0 - 1.0) * scale as f64 * 8000.0
    }))
}

fn read_tags(body: &mut Body) -> Result<()> {
    let registries = body.count()?;
    let mut blocks = false;
    for _ in 0..registries {
        blocks |= body.string()? == "minecraft:block";
        for _ in 0..body.count()? {
            body.string()?;
            for _ in 0..body.count()? {
                body.var()?;
            }
        }
    }
    ensure!(blocks, "no block tags, so tools would not work");
    Ok(())
}

/// Until 1.17 the lists had no names, only an order: blocks, items, fluids and,
/// from 1.14, entity types.
fn read_old_tags(protocol: i32, body: &mut Body) -> Result<()> {
    let mut wool = false;
    for list in 0..if protocol < V1_14 { 3 } else { 4 } {
        for _ in 0..body.count()? {
            let name = body.string()?;
            let count = body.count()?;
            wool |= list == 0 && name == "minecraft:wool" && count > 0;
            for _ in 0..count {
                body.var()?;
            }
        }
    }
    ensure!(wool, "no wool tag, so shears would be slow");
    Ok(())
}

fn item(id: i32, damage: i16, count: i32, name: &str, lore: &[String]) -> String {
    format!("{id}:{damage}x{count} '{name}' {lore:?}")
}

#[rustfmt::skip]
const ALL_OUT: &[Out] = &[
    Out::Login, Out::Respawn, Out::Position, Out::GameEvent, Out::Chat, Out::SystemChat,
    Out::ActionBar, Out::Disconnect, Out::KeepAlive, Out::SpawnPosition, Out::Health,
    Out::Abilities, Out::HeldSlot, Out::Chunk, Out::UnloadChunk, Out::Light, Out::Acknowledge,
    Out::Attributes, Out::Block, Out::Blocks, Out::WindowItems, Out::SetSlot, Out::SetCursor,
    Out::OpenWindow, Out::CloseWindow, Out::Transaction, Out::Objective, Out::DisplayObjective,
    Out::Score, Out::ResetScore, Out::SpawnEntity, Out::SpawnMob, Out::SpawnPlayer,
    Out::Metadata, Out::Equipment, Out::Move, Out::MoveLook, Out::Look, Out::Teleport,
    Out::PositionSync, Out::HeadYaw, Out::Velocity, Out::Animation, Out::Swing, Out::Status,
    Out::Damage, Out::HurtAnimation, Out::Destroy, Out::PlayerInfo, Out::PlayerRemove, Out::Commands,
    Out::Suggestions, Out::ViewPosition, Out::ViewDistance, Out::SimulationDistance, Out::Tags,
    Out::Sound, Out::Collect, Out::WorldEvent, Out::OldTitle, Out::Title, Out::Subtitle,
    Out::TitleTimes, Out::ClearTitles, Out::ListHeader, Out::Team, Out::BossBar, Out::BlockEvent,
    Out::BlockBreak, Out::Particle, Out::Effect, Out::RemoveEffect, Out::Experience, Out::Camera,
    Out::Passengers, Out::Cooldown, Out::Time, Out::SpawnGlobal, Out::Payload,
    Out::ConfigRegistry, Out::ConfigFeatures, Out::ConfigTags, Out::ConfigFinish,
    Out::ConfigPacks, Out::ConfigPayload,
];

fn check(found: &[String], expected: &[String]) -> Result<()> {
    ensure!(
        found == expected,
        "expected {expected:#?}\nbut got {found:#?}"
    );
    Ok(())
}

fn status(server: &mut Server, table: &'static Table) -> Result<()> {
    let mut peer = Peer::connect(server.address, table, 1)?;
    peer.send(0, |_| Ok(()))?;
    let response = peer.expect(server, 0, |body| body.string())?;
    let response: Json = serde_json::from_str(&response)?;
    ensure!(
        response["version"]["protocol"] == table.protocol,
        "status answers {}",
        response["version"]
    );
    ensure!(
        response["version"]["name"] == format!("Rustbed {}", releases()),
        "status names {}",
        response["version"]
    );
    peer.send(1, |out| 0x0102_0304_0506_0708i64.encode(out))?;
    let pong = peer.expect(server, 1, |body| body.i64())?;
    ensure!(pong == 0x0102_0304_0506_0708, "wrong pong");
    Ok(())
}

/// Logs in and reads everything the game sends to a new player.
fn join(server: &mut Server, peer: &mut Peer, name: &str) -> Result<Entity> {
    let protocol = peer.protocol;
    server.app.world_mut().resource_mut::<Heard>().0.clear();
    // Alternate, so that registries are sent both ways.
    peer.login(server, name, protocol % 2 == 0)?;
    let started = Instant::now();
    let player = loop {
        server.tick();
        if let Some(player) = server.player(name) {
            break player;
        }
        ensure!(
            started.elapsed() < PATIENCE,
            "the player never reached the game"
        );
        std::thread::sleep(Duration::from_micros(200));
    };
    if protocol < V1_20_2 {
        peer.settings(peer.table.serverbound[In::Settings as usize])?;
    }
    // The skin parts in the settings show up on the player, so wait for them.
    while !server
        .app
        .world()
        .resource::<Heard>()
        .0
        .iter()
        .any(|(from, id, _)| *from == player && *id == ClientSettingsC2s::ID)
    {
        ensure!(started.elapsed() < PATIENCE, "the settings got lost");
        server.tick();
        std::thread::sleep(Duration::from_micros(200));
    }
    for _ in 0..3 {
        server.tick();
    }
    let said = peer.flush(server, player)?;
    let count = |start: &str| said.iter().filter(|line| line.starts_with(start)).count();
    for required in [
        "login ",
        "position ",
        // The inventory is still empty; this is what holds the cursor.
        "slot -1/-1 empty",
        "attack speed ",
        "listed Observer",
        "brand Rustbed",
        "meta ",
        "chunk",
    ] {
        let required = required.trim_end_matches(' ');
        ensure!(
            count(required) > 0,
            "no {required:?} after joining: {said:?}"
        );
    }
    ensure!(count("login ") == 1, "joined twice");
    ensure!(count("say ") == 0, "talked to on joining: {said:?}");
    let spawns = |kind: &str| {
        said.iter()
            .filter(|line| line.starts_with("spawn ") && line.contains(kind))
            .count()
    };
    // The other player and the five lobby guides, who look like players.
    ensure!(spawns(" player ") == 6, "a player or a guide is missing");
    for (from, line) in [
        // The commands of the game come first, then those of other features.
        (V1_13, "commands help solo doubles "),
        (V1_20_3, "event 13 0"),
    ] {
        ensure!(
            protocol < from || said.iter().any(|said| said.starts_with(line)),
            "no {line:?} after joining"
        );
    }
    if (V1_13..V1_20_2).contains(&protocol) {
        ensure!(count("tags") == 1, "no tags after joining");
    }
    check_world(peer)?;
    let bricks = since(known::BRICKS, protocol);
    ensure!(
        peer.seen.states.contains(&bricks),
        "stone bricks ({bricks}) are not in the lobby: {:?}",
        peer.seen.states
    );
    let cobblestone = if protocol < V1_13 { 4 << 4 } else { 14 };
    ensure!(
        peer.seen.states.contains(&cobblestone),
        "no cobblestone in the lobby"
    );
    Ok(player)
}

fn check_world(peer: &Peer) -> Result<()> {
    let seen = &peer.seen;
    let plains = seen.index("minecraft:worldgen/biome", "minecraft:plains");
    // Before 1.16.2 biomes are numbered by the game itself.
    let plains = plains.unwrap_or(1);
    ensure!(
        seen.biomes.iter().eq([plains].iter()),
        "biomes {:?} instead of plains {plains}",
        seen.biomes
    );
    let lights = if (V1_14..V1_18).contains(&peer.protocol) {
        seen.chunks
    } else {
        0
    };
    ensure!(
        seen.lights == lights,
        "{} light packets for {} chunks",
        seen.lights,
        seen.chunks
    );
    Ok(())
}

/// Sends one of every kind of packet the game uses and reads the translations.
fn translations(server: &mut Server, peer: &mut Peer, player: Entity) -> Result<()> {
    let protocol = peer.protocol;
    let before = |first: i32| protocol < first;
    let sword = since(known::SWORD, protocol);
    let wool = since(known::WOOL, protocol);
    let lore = vec!["4 iron".to_owned()];
    let named = item(sword, 0, 1, "Sharp", &lore);
    let mut stack = ItemStack::new(ItemKind::WoodenSword, 1, None);
    let mut display = Compound::new();
    display.insert("Name", r#"{"text":"Sharp"}"#);
    display.insert(
        "Lore",
        List::String(vec![r#"{"text":"4 iron"}"#.to_owned()]),
    );
    let mut data = Compound::new();
    data.insert("display", display);
    stack.nbt = Some(data);
    let plain_sword = item(sword, 0, 1, "", &[]);

    macro_rules! step {
        ($label:expr, [$($packet:expr),+ $(,)?], $expected:expr) => {{
            $(server.send(player, &$packet)?;)+
            let expected: Vec<String> = $expected;
            peer.flush(server, player)
                .and_then(|said| check(&said, &expected))
                .context($label)?;
        }};
    }

    step!(
        "text",
        [
            GameMessageS2c {
                chat: Cow::Owned("Hello".into_text()),
                overlay: false,
            },
            GameMessageS2c {
                chat: Cow::Owned("Above".into_text()),
                overlay: true,
            },
            OverlayMessageS2c {
                action_bar_text: Cow::Owned("Respawning".into_text()),
            },
        ],
        vec![
            "say Hello".into(),
            "bar Above".into(),
            "bar Respawning".into()
        ]
    );
    step!(
        "player state",
        [
            PlayerSpawnPositionS2c {
                position: BlockPos::new(-7, 70, 9),
                angle: 90.0,
            },
            HealthUpdateS2c {
                health: 7.5,
                food: VarInt(20),
                food_saturation: 5.0,
            },
            UpdateSelectedSlotS2c { slot: 3 },
            GameStateChangeS2c {
                kind: game_state_change_s2c::GameEventKind::ChangeGameMode,
                value: 3.0,
            },
            KeepAliveS2c { id: 77 },
        ],
        vec![
            "spawnpoint -7 70 9".into(),
            "health 7.5 20 5".into(),
            "held 3".into(),
            "event 3 3".into(),
            "ping 77".into(),
        ]
    );
    step!(
        "abilities",
        [PlayerAbilitiesS2c {
            flags: PlayerAbilitiesFlags::new().with_allow_flying(true),
            flying_speed: 0.05,
            fov_modifier: 0.1,
        }],
        vec!["abilities 4 0.05 0.1".into()]
    );

    let position = BlockPos::new(-3, 66, 5);
    let changed = [ChunkDeltaUpdateEntry::new()
        .with_off_x(13)
        .with_off_y(2)
        .with_off_z(5)
        .with_block_state(BlockState::RED_WOOL.to_raw().into())];
    let mut expected = vec![
        format!("block -3 66 5 {wool}"),
        format!("blocks -3 66 5 {wool}"),
    ];
    if !before(V1_19) {
        expected.push("acknowledge 4".into());
    }
    expected.push("unload -2 3".into());
    if !before(V1_14) {
        expected.push("view -2 3".into());
        expected.push("view distance 4".into());
    }
    if !before(V1_18) {
        expected.push("simulation distance 6".into());
    }
    step!(
        "world",
        [
            BlockUpdateS2c {
                position,
                block_id: BlockState::RED_WOOL,
            },
            ChunkDeltaUpdateS2c {
                chunk_sect_pos: ChunkSectionPos::new(-1, 4, 0),
                blocks: Cow::Borrowed(&changed),
            },
            PlayerActionResponseS2c {
                sequence: VarInt(4),
            },
            UnloadChunkS2c {
                pos: ChunkPos::new(-2, 3),
            },
            ChunkRenderDistanceCenterS2c {
                chunk_x: VarInt(-2),
                chunk_z: VarInt(3),
            },
            ChunkLoadDistanceS2c {
                view_distance: VarInt(4),
            },
            SimulationDistanceS2c {
                simulation_distance: VarInt(6),
            },
        ],
        expected
    );

    let mut slots = vec![ItemStack::EMPTY; 46];
    slots[36] = stack.clone();
    let mut expected = vec![format!("contents 0/46 [36={named}]")];
    if before(V1_17_1) {
        // The carried item is not part of the contents yet.
        expected.push(format!("slot -1/-1 {plain_sword}"));
    } else {
        expected[0] += &format!(" cursor {plain_sword}");
    }
    expected.push(format!("slot 0/37 {named}"));
    expected.push(format!("slot -1/-1 {named}"));
    step!(
        "inventory",
        [
            InventoryS2c {
                window_id: 0,
                state_id: VarInt(5),
                slots: Cow::Borrowed(&slots),
                carried_item: Cow::Owned(ItemStack::new(ItemKind::WoodenSword, 1, None)),
            },
            ScreenHandlerSlotUpdateS2c {
                window_id: 0,
                state_id: VarInt(6),
                slot_idx: 37,
                slot_data: Cow::Borrowed(&stack),
            },
            ScreenHandlerSlotUpdateS2c {
                window_id: -1,
                state_id: VarInt(7),
                slot_idx: -1,
                slot_data: Cow::Borrowed(&stack),
            },
        ],
        expected
    );

    let mut shop = vec![ItemStack::EMPTY; 45];
    shop[0] = stack.clone();
    // A shop window shows its nine slots, then the player's own.
    let mut expected = vec![
        "open 1 Item Shop x9".to_owned(),
        format!("contents 1/45 [0={named}, 36={named}, 37={named}]"),
    ];
    if before(V1_17_1) {
        expected.push("slot -1/-1 empty".into());
    } else {
        expected[1] += " cursor empty";
    }
    expected.push("close 1".into());
    step!(
        "shop window",
        [
            OpenScreenS2c {
                window_id: VarInt(1),
                window_type: WindowType::Generic9x1,
                window_title: Cow::Owned("Item Shop".into_text()),
            },
            InventoryS2c {
                window_id: 1,
                state_id: VarInt(8),
                slots: Cow::Borrowed(&shop),
                carried_item: Cow::Owned(ItemStack::EMPTY),
            },
            CloseScreenS2c { window_id: 1 },
        ],
        expected
    );

    let update = |score| ScoreboardPlayerUpdateAction::Update {
        objective_name: "rustbed",
        objective_score: VarInt(score),
    };
    step!(
        "scoreboard",
        [
            ScoreboardObjectiveUpdateS2c {
                objective_name: "rustbed",
                mode: ObjectiveMode::Create {
                    objective_display_name: Cow::Owned("BED WARS".into_text()),
                    render_type: ObjectiveRenderType::Integer,
                },
            },
            ScoreboardDisplayS2c {
                position: ScoreboardPosition::Sidebar,
                score_name: "rustbed",
            },
            ScoreboardPlayerUpdateS2c {
                entity_name: "Red: Out",
                action: update(3),
            },
            ScoreboardPlayerUpdateS2c {
                entity_name: "Red: Out",
                action: ScoreboardPlayerUpdateAction::Remove {
                    objective_name: "rustbed",
                },
            },
            ScoreboardObjectiveUpdateS2c {
                objective_name: "rustbed",
                mode: ObjectiveMode::Remove,
            },
        ],
        {
            let mut shown = vec![
                "objective rustbed 0 BED WARS".into(),
                "display 1 rustbed".into(),
                "score Red: Out rustbed 3".into(),
                "unscore Red: Out rustbed".into(),
                "objective rustbed removed".into(),
            ];
            // The sidebar's red numbers are hidden where the release can.
            if !before(V1_20_3) {
                shown.insert(2, "objective rustbed 2 BED WARS blank".into());
            }
            shown
        }
    );

    entities(server, peer, player, &stack, &named).context("entities")?;

    let mut expected = Vec::new();
    let keep = if before(V1_19_3) { 1 } else { 3 };
    for keep in [0, keep] {
        if before(V1_16) {
            // The new player of those clients has no attributes of the old one.
            expected.push("respawn mode 1".to_owned());
            expected.push(format!(
                "attributes 0 [\"armor=0\", \"attack_speed=1024\", \"max_health=20\", \
                 \"movement_speed={}\"]",
                f64::from(0.1f32)
            ));
        } else {
            expected.push(format!("respawn mode 1 keep {keep}"));
        }
        if !before(V1_20_3) {
            expected.push("event 13 0".into());
        }
    }
    let sound = |sound: Sound, category| PlaySoundS2c {
        id: SoundId::Direct {
            id: sound.to_ident().into(),
            range: None,
        },
        category,
        position: IVec3::new(12, 520, -20),
        volume: 1.0,
        pitch: 1.0,
        seed: 5,
    };
    let [cloth, note, dragon] = if before(V1_13) {
        ["cloth", "note", "enderdragon"]
    } else {
        ["wool", "note_block", "ender_dragon"]
    };
    let broken = if before(V1_13) { 35 | 14 << 12 } else { wool };
    let own = peer.own;
    step!(
        "sounds",
        [
            sound(Sound::BlockWoolPlace, SoundCategory::Block),
            sound(Sound::BlockNoteBlockHat, SoundCategory::Player),
            sound(Sound::EntityEnderDragonGrowl, SoundCategory::Player),
            sound(Sound::EntityPlayerLevelup, SoundCategory::Player),
            WorldEventS2c {
                event: 2001,
                location: position,
                data: BlockState::RED_WOOL.to_raw().into(),
                disable_relative_volume: false,
            },
            ItemPickupAnimationS2c {
                collected_entity_id: VarInt(77),
                collector_entity_id: VarInt(78),
                pickup_item_count: VarInt(16),
            },
            ItemPickupAnimationS2c {
                collected_entity_id: VarInt(77),
                collector_entity_id: VarInt(0),
                pickup_item_count: VarInt(16),
            },
        ],
        vec![
            format!("sound minecraft:block.{cloth}.place 4 12 520 -20 1 1"),
            format!("sound minecraft:block.{note}.hat 7 12 520 -20 1 1"),
            format!("sound minecraft:entity.{dragon}.growl 7 12 520 -20 1 1"),
            "sound minecraft:entity.player.levelup 7 12 520 -20 1 1".into(),
            format!(
                "event 2001 {} {} {} {broken} false",
                position.x, position.y, position.z
            ),
            "collect 77 78 x16".into(),
            format!("collect 77 {own} x16"),
        ]
    );
    let respawn = |copy_metadata| PlayerRespawnS2c {
        dimension_type_name: ident!("overworld").into(),
        dimension_name: ident!("overworld").into(),
        hashed_seed: 9,
        game_mode: GameMode::Creative,
        previous_game_mode: Default::default(),
        is_debug: false,
        is_flat: true,
        copy_metadata,
        last_death_location: None,
        portal_cooldown: VarInt(0),
    };
    step!("respawn", [respawn(false), respawn(true)], expected);
    step!(
        "position",
        [PlayerPositionLookS2c {
            position: DVec3::new(1.5, 80.0, -2.5),
            yaw: 45.0,
            pitch: -10.0,
            flags: PlayerPositionLookFlags::new().with_y_rot(true),
            teleport_id: VarInt(9),
        }],
        vec!["position 1.5 80 -2.5 45 -10 flags 8 #9".into()]
    );
    Ok(())
}

fn entities(
    server: &mut Server,
    peer: &mut Peer,
    player: Entity,
    stack: &ItemStack,
    named: &str,
) -> Result<()> {
    let protocol = peer.protocol;
    const MOB: i32 = 9001;
    const DROP: i32 = 9002;
    const HUMAN: i32 = 9003;
    let at = DVec3::new(1.0, 65.0, 2.0);
    let spawn = |id, kind: EntityKind| EntitySpawnS2c {
        entity_id: VarInt(id),
        object_uuid: Uuid::from_u128(id as u128),
        kind: VarInt(kind.get()),
        position: at,
        pitch: ByteAngle(0),
        yaw: ByteAngle(64),
        head_yaw: ByteAngle(64),
        data: VarInt(0),
        velocity: Velocity([0; 3]),
    };
    let id = VarInt(MOB);
    let mut expected = Vec::new();
    for packet in [
        spawn(MOB, EntityKind::VILLAGER),
        spawn(DROP, EntityKind::ITEM),
    ] {
        server.send(player, &packet)?;
    }
    server.send(
        player,
        &PlayerSpawnS2c {
            entity_id: VarInt(HUMAN),
            player_uuid: Uuid::from_u128(1),
            position: at,
            yaw: ByteAngle(0),
            pitch: ByteAngle(0),
        },
    )?;
    expected.push(format!("spawn {MOB} villager 1 65 2"));
    expected.push(format!("spawn {DROP} item 1 65 2"));
    if (V1_14..V1_21_9).contains(&protocol) {
        // Or the client pushes it in a random direction.
        expected.push(format!("velocity {DROP} 0 0 0"));
    }
    expected.push(format!("spawn {HUMAN} player 1 65 2"));
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("spawning")?;

    // Metadata as the game encodes it: index, type, value.
    let tracked = |id: i32, fields: &[(u8, i32, &[u8])]| -> Result<(VarInt, Vec<u8>)> {
        let mut data = Vec::new();
        for (index, kind, value) in fields {
            index.encode(&mut data)?;
            VarInt(*kind).encode(&mut data)?;
            data.extend_from_slice(value);
        }
        data.push(255);
        Ok((VarInt(id), data))
    };
    let mut name = vec![1];
    r#"{"text":"Shop"}"#.encode(&mut name)?;
    let mut dropped = Vec::new();
    stack.encode(&mut dropped)?;
    let health = 7.5f32.to_be_bytes();
    for (id, data) in [
        tracked(
            MOB,
            &[(0, 0, &[2]), (2, 6, &name), (3, 8, &[1]), (4, 8, &[1])],
        )?,
        tracked(DROP, &[(8, 7, &dropped)])?,
        tracked(
            HUMAN,
            &[
                (0, 0, &[2]),
                (6, 20, &[5]),
                (8, 0, &[1]),
                (9, 3, &health),
                (17, 0, &[0x7f]),
                (18, 0, &[1]),
            ],
        )?,
    ] {
        server.send(
            player,
            &EntityTrackerUpdateS2c {
                entity_id: id,
                tracked_values: RawBytes(&data),
            },
        )?;
    }
    // Poses only arrived in 1.14.
    let pose = if protocol < V1_14 { "" } else { "6=5, " };
    let expected = vec![
        format!("meta {MOB} [flags=2, 2=Shop, 3=true, 4=true]"),
        format!("meta {DROP} [first={named}]"),
        format!("meta {HUMAN} [flags=2, {pose}first=1, second=7.5, skin=127, hand=1]"),
    ];
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("metadata")?;

    server.send(
        player,
        &EntityEquipmentUpdateS2c {
            entity_id: VarInt(HUMAN),
            equipment: vec![
                EquipmentEntry {
                    slot: 0,
                    item: stack.clone(),
                },
                EquipmentEntry {
                    slot: 5,
                    item: ItemStack::EMPTY,
                },
            ],
        },
    )?;
    let expected = if protocol < V1_16 {
        vec![
            format!("equip {HUMAN} 0={named}"),
            format!("equip {HUMAN} 5=empty"),
        ]
    } else {
        vec![format!("equip {HUMAN} 0={named}, 5=empty")]
    };
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("equipment")?;

    server.send(
        player,
        &MoveRelativeS2c {
            entity_id: id,
            delta: [100, -200, 300],
            on_ground: true,
        },
    )?;
    server.send(
        player,
        &RotateAndMoveRelativeS2c {
            entity_id: id,
            delta: [1, 2, 3],
            yaw: ByteAngle(64),
            pitch: ByteAngle(32),
            on_ground: true,
        },
    )?;
    server.send(
        player,
        &RotateS2c {
            entity_id: id,
            yaw: ByteAngle(128),
            pitch: ByteAngle(16),
            on_ground: true,
        },
    )?;
    server.send(
        player,
        &EntitySetHeadYawS2c {
            entity_id: id,
            head_yaw: ByteAngle(32),
        },
    )?;
    server.send(
        player,
        &EntityPositionS2c {
            entity_id: id,
            position: at,
            yaw: ByteAngle(64),
            pitch: ByteAngle(0),
            on_ground: true,
        },
    )?;
    server.send(
        player,
        &EntityVelocityUpdateS2c {
            entity_id: id,
            velocity: Velocity([4000, -8000, 0]),
        },
    )?;
    for animation in [0, 4] {
        server.send(
            player,
            &EntityAnimationS2c {
                entity_id: id,
                animation,
            },
        )?;
    }
    server.send(
        player,
        &EntityStatusS2c {
            entity_id: MOB,
            entity_status: 3,
        },
    )?;
    server.send(
        player,
        &EntityDamageS2c {
            entity_id: id,
            source_type_id: VarInt(0),
            source_cause_id: VarInt(HUMAN + 1),
            source_direct_id: VarInt(HUMAN + 1),
            source_pos: None,
        },
    )?;
    server.send(
        player,
        &EntityAttributesS2c {
            entity_id: id,
            properties: vec![AttributeProperty {
                key: ident!("generic.attack_speed").into(),
                value: 1024.0,
                modifiers: Vec::new(),
            }],
        },
    )?;
    let expected = vec![
        format!("move {MOB} [100, -200, 300]"),
        format!("move {MOB} [1, 2, 3] turn 64 32"),
        format!("look {MOB} 128 16"),
        format!("head {MOB} 32"),
        format!("teleport {MOB} 1 65 2 90 0"),
        format!("velocity {MOB} 4000 -8000 0"),
        format!("animation {MOB} swing"),
        format!("animation {MOB} crit"),
        format!("status {MOB} 3"),
        format!("status {MOB} 2"),
        format!("attack speed {MOB} 1024"),
    ];
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("movement and effects")?;

    // Valence calls every client's own player 0.
    server.send(
        player,
        &EntityStatusS2c {
            entity_id: 0,
            entity_status: 3,
        },
    )?;
    server.send(
        player,
        &EntityVelocityUpdateS2c {
            entity_id: VarInt(0),
            velocity: Velocity([4000, -8000, 0]),
        },
    )?;
    server.send(
        player,
        &EntityTrackerUpdateS2c {
            entity_id: VarInt(0),
            tracked_values: RawBytes(&[0, 0, 2, 255]),
        },
    )?;
    let own = peer.own;
    let expected = vec![
        format!("status {own} 3"),
        format!("velocity {own} 4000 -8000 0"),
        format!("meta {own} [flags=2]"),
    ];
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("the client's own player")?;

    let listed = Uuid::from_u128(2);
    let entry = player_list_s2c::PlayerListEntry {
        player_uuid: listed,
        username: "Bob",
        properties: Cow::Borrowed(&[]),
        chat_data: None,
        listed: true,
        ping: 42,
        game_mode: GameMode::Survival,
        display_name: None,
    };
    server.send(
        player,
        &PlayerListS2c {
            actions: player_list_s2c::PlayerListActions::new()
                .with_add_player(true)
                .with_update_game_mode(true)
                .with_update_listed(true)
                .with_update_latency(true),
            entries: Cow::Borrowed(std::slice::from_ref(&entry)),
        },
    )?;
    server.send(
        player,
        &PlayerRemoveS2c {
            uuids: Cow::Borrowed(&[listed]),
        },
    )?;
    server.send(
        player,
        &EntitiesDestroyS2c {
            entity_ids: Cow::Borrowed(&[VarInt(MOB), VarInt(DROP), VarInt(HUMAN)]),
        },
    )?;
    let mut expected = vec!["listed Bob 0 42".to_owned(), "unlisted 1".into()];
    // 1.17 alone removes one entity at a time.
    if protocol == V1_17 {
        expected.extend([MOB, DROP, HUMAN].map(|id| format!("destroy [{id}]")));
    } else {
        expected.push(format!("destroy [{MOB}, {DROP}, {HUMAN}]"));
    }
    peer.flush(server, player)
        .and_then(|said| check(&said, &expected))
        .context("player list and removal")
}

fn said<P>(packet: &P) -> (i32, String)
where
    P: Packet + std::fmt::Debug,
{
    (P::ID, format!("{packet:?}"))
}

/// Prints what the adapter handed to the game.
fn printed(id: i32, mut data: &[u8]) -> Result<String> {
    macro_rules! any {
        ($($packet:ty),+) => {
            match id {
                $(<$packet>::ID => {
                    let packet = <$packet>::decode(&mut data)?;
                    ensure!(data.is_empty(), "the game gets bytes left over: {packet:?}");
                    format!("{packet:?}")
                })+
                other => bail!("the game gets packet {other}"),
            }
        };
    }
    Ok(any!(
        ClientSettingsC2s<'_>,
        TeleportConfirmC2s,
        PositionAndOnGroundC2s,
        LookAndOnGroundC2s,
        FullC2s,
        OnGroundOnlyC2s,
        KeepAliveC2s,
        UpdateSelectedSlotC2s,
        HandSwingC2s,
        CommandExecutionC2s<'_>,
        ClientCommandC2s,
        PlayerActionC2s,
        PlayerInteractBlockC2s,
        PlayerInteractItemC2s,
        PlayerInteractEntityC2s,
        CloseHandledScreenC2s,
        SpectatorTeleportC2s,
        ClickSlotC2s<'_>
    ))
}

/// Writes every kind of packet a client of this release sends and checks what
/// the game receives.
fn serverbound(server: &mut Server, peer: &mut Peer, player: Entity, joined: &[i32]) -> Result<()> {
    let protocol = peer.protocol;
    let table = peer.table;
    let id = |packet: In| table.serverbound[packet as usize];
    let known = |ids: Since| since(ids, protocol);
    let mut expected = Vec::new();
    server.app.world_mut().resource_mut::<Heard>().0.clear();

    // Movement only counts once the teleports of joining are confirmed.
    for &teleport in joined {
        peer.send(known(known::CONFIRM), |out| VarInt(teleport).encode(out))?;
        expected.push(said(&TeleportConfirmC2s {
            teleport_id: VarInt(teleport),
        }));
    }

    let spot = DVec3::from(LOBBY) + DVec3::new(0.5, 0.0, 0.25);
    peer.send(known(known::MOVE), |out| {
        spot.encode(&mut *out)?;
        1u8.encode(out)
    })?;
    expected.push(said(&PositionAndOnGroundC2s {
        position: spot,
        on_ground: true,
    }));
    peer.send(id(In::Look), |out| {
        30f32.encode(&mut *out)?;
        15f32.encode(&mut *out)?;
        1u8.encode(out)
    })?;
    expected.push(said(&LookAndOnGroundC2s {
        yaw: 30.0,
        pitch: 15.0,
        on_ground: true,
    }));
    peer.send(id(In::PositionLook), |out| {
        spot.encode(&mut *out)?;
        40f32.encode(&mut *out)?;
        5f32.encode(&mut *out)?;
        1u8.encode(out)
    })?;
    expected.push(said(&FullC2s {
        position: spot,
        yaw: 40.0,
        pitch: 5.0,
        on_ground: true,
    }));
    peer.send(id(In::Ground), |out| 1u8.encode(out))?;
    expected.push(said(&OnGroundOnlyC2s { on_ground: true }));

    peer.send(id(In::HeldSlot), |out| 3i16.encode(out))?;
    expected.push(said(&UpdateSelectedSlotC2s { slot: 3 }));
    peer.send(id(In::Swing), |out| {
        if protocol < V26_3 {
            VarInt(0).encode(out)?;
        }
        Ok(())
    })?;
    expected.push(said(&HandSwingC2s { hand: Hand::Main }));

    peer.send(known(known::SAY), |out| {
        if protocol < V1_19 {
            return "/rejoin".encode(out);
        }
        "rejoin".encode(&mut *out)?;
        if protocol < V1_20_5 {
            0i64.encode(&mut *out)?; // Time.
            0i64.encode(&mut *out)?; // Salt.
            VarInt(0).encode(&mut *out)?; // No signatures.
            if protocol < V1_19_1 {
                false.encode(out)?; // No signed preview.
            } else if protocol < V1_19_3 {
                false.encode(&mut *out)?;
                VarInt(0).encode(&mut *out)?; // Earlier messages.
                false.encode(out)?; // Rejected message.
            } else {
                VarInt(0).encode(&mut *out)?;
                [0u8; 3].encode(out)?;
            }
        }
        Ok(())
    })?;
    expected.push(said(&CommandExecutionC2s {
        command: Bounded("rejoin"),
        timestamp: 0,
        salt: 0,
        argument_signatures: Vec::new(),
        message_count: VarInt(0),
        acknowledgement: FixedBitSet([0; 3]),
    }));

    // The numbers of sprinting and sneaking moved as 1.21.6 dropped sneaking
    // from this list, and moved it to the input packet.
    let command = |peer: &mut Peer, action: i32| {
        peer.send(id(In::Command), |out| {
            VarInt(5).encode(&mut *out)?;
            VarInt(action).encode(&mut *out)?;
            VarInt(0).encode(out)
        })
    };
    let sprint = if protocol < V1_21_6 { 3 } else { 1 };
    for (action, kind) in [
        (sprint, ClientCommand::StartSprinting),
        (sprint + 1, ClientCommand::StopSprinting),
    ] {
        command(peer, action)?;
        expected.push(said(&ClientCommandC2s {
            entity_id: VarInt(5),
            action: kind,
            jump_boost: VarInt(0),
        }));
    }
    for (pressed, kind) in [
        (true, ClientCommand::StartSneaking),
        (false, ClientCommand::StopSneaking),
    ] {
        if protocol < V1_21_6 {
            command(peer, i32::from(!pressed))?;
        } else {
            peer.send(id(In::Input), |out| (u8::from(pressed) << 5).encode(out))?;
        }
        expected.push(said(&ClientCommandC2s {
            entity_id: VarInt(0),
            action: kind,
            jump_boost: VarInt(0),
        }));
    }

    let block = BlockPos::new(2, 64, -3);
    let pack = |out: &mut Vec<u8>| {
        let (x, y, z) = (block.x as u64, block.y as u64, block.z as u64);
        let (x, y, z) = (x & 0x3ff_ffff, y & 0xfff, z & 0x3ff_ffff);
        if protocol < V1_14 {
            (x << 38 | y << 26 | z).encode(out)
        } else {
            (x << 38 | z << 12 | y).encode(out)
        }
    };
    // 1.19 numbers the client's actions itself.
    let mut sequence = 0;
    let mut next = || {
        sequence += 1;
        VarInt(sequence)
    };
    // 26.3 added a change of direction after the first action.
    let finished = if protocol < V26_3 { 2 } else { 3 };
    for (number, action) in [
        (0, PlayerAction::StartDestroyBlock),
        (finished, PlayerAction::StopDestroyBlock),
    ] {
        let sequence = next();
        peer.send(id(In::Dig), |out| {
            VarInt(number).encode(&mut *out)?;
            pack(out)?;
            1u8.encode(&mut *out)?; // Top face.
            if protocol >= V1_19 {
                sequence.encode(out)?;
            }
            Ok(())
        })?;
        expected.push(said(&PlayerActionC2s {
            action,
            position: block,
            direction: Direction::Up,
            sequence,
        }));
    }
    let placed = next();
    peer.send(known(known::PLACE), |out| {
        if protocol >= V1_14 {
            VarInt(0).encode(&mut *out)?; // Main hand.
        }
        pack(out)?;
        VarInt(1).encode(&mut *out)?;
        if protocol < V1_14 {
            VarInt(0).encode(&mut *out)?;
        }
        if protocol < V1_11 {
            [8u8, 16, 4].encode(&mut *out)?;
        } else {
            Vec3::new(0.5, 1.0, 0.25).encode(&mut *out)?;
        }
        if protocol >= V1_14 {
            false.encode(&mut *out)?; // Inside the block.
        }
        if protocol >= V1_21_2 {
            false.encode(&mut *out)?; // World border.
        }
        if protocol >= V1_19 {
            placed.encode(out)?;
        }
        Ok(())
    })?;
    expected.push(said(&PlayerInteractBlockC2s {
        hand: Hand::Main,
        position: block,
        face: Direction::Up,
        cursor_pos: Vec3::new(0.5, 1.0, 0.25),
        head_inside_block: false,
        sequence: placed,
    }));
    let used = next();
    peer.send(id(In::UseItem), |out| {
        VarInt(1).encode(&mut *out)?; // Off hand.
        if protocol >= V1_19 {
            used.encode(&mut *out)?;
        }
        if protocol >= V1_21 {
            [-70f32, 12.0].encode(out)?;
        }
        Ok(())
    })?;
    if protocol >= V1_21 {
        // The aim came in a packet of its own before.
        expected.push(said(&LookAndOnGroundC2s {
            yaw: -70.0,
            pitch: 12.0,
            on_ground: true,
        }));
    }
    expected.push(said(&PlayerInteractItemC2s {
        hand: Hand::Off,
        sequence: used,
    }));

    // Nothing has this ID, so the game ignores the click.
    let target = VarInt(9999);
    if protocol < V26_1 {
        peer.send(id(In::UseEntity), |out| {
            target.encode(&mut *out)?;
            VarInt(1).encode(&mut *out)?; // Attack.
            if protocol >= V1_16 {
                false.encode(out)?;
            }
            Ok(())
        })?;
    } else {
        peer.send(id(In::Attack), |out| target.encode(out))?;
    }
    expected.push(said(&PlayerInteractEntityC2s {
        entity_id: target,
        interact: EntityInteraction::Attack,
        sneaking: false,
    }));
    peer.send(id(In::UseEntity), |out| {
        target.encode(&mut *out)?;
        if protocol < V26_1 {
            VarInt(0).encode(&mut *out)?; // Interact.
            VarInt(0).encode(&mut *out)?;
        } else {
            VarInt(0).encode(&mut *out)?;
            0u8.encode(&mut *out)?; // No offset.
        }
        if protocol >= V1_16 {
            false.encode(out)?;
        }
        Ok(())
    })?;
    expected.push(said(&PlayerInteractEntityC2s {
        entity_id: target,
        interact: EntityInteraction::Interact(Hand::Main),
        sneaking: false,
    }));
    peer.send(id(In::Spectate), |out| Uuid::from_u128(3).encode(out))?;
    expected.push(said(&SpectatorTeleportC2s {
        target: Uuid::from_u128(3),
    }));
    peer.send(id(In::CloseWindow), |out| 0u8.encode(out))?;
    expected.push(said(&CloseHandledScreenC2s { window_id: 0 }));

    hear(server, player, &expected)?;
    let position = server
        .app
        .world()
        .get::<Position>(player)
        .context("no position")?;
    ensure!(position.0 == spot, "the player did not move: {position:?}");
    ensure!(
        server.app.world().get::<OnGround>(player).is_some(),
        "no ground state"
    );

    let answers = peer.flush(server, player)?;
    ensure!(
        answers
            .iter()
            .any(|line| line.starts_with("say ") && line.contains("There is no match to rejoin.")),
        "the command got no answer: {answers:?}"
    );
    // Releases before 1.13 ask for the commands too, later ones only for what
    // the command tree leaves to the server.
    let (typed, expected) = if protocol < V1_13 {
        ("/pl", "\"/play\"")
    } else {
        ("/stats ", "Suggested")
    };
    let other = Username("Suggested".into());
    let other = server.app.world_mut().spawn(other).id();
    peer.send(id(In::Suggest), |out| {
        if protocol >= V1_13 {
            VarInt(5).encode(&mut *out)?;
        }
        typed.encode(&mut *out)?;
        if (V1_9_1..V1_13).contains(&protocol) {
            false.encode(&mut *out)?;
        }
        if protocol < V1_13 {
            false.encode(out)?;
        }
        Ok(())
    })?;
    let (packet, line) = peer.next(server)?;
    ensure!(
        packet == Out::Suggestions && line.contains(expected),
        "suggestions: {line}"
    );
    server.app.world_mut().despawn(other);
    click(server, peer, player).context("click")
}

/// Waits until the game has received exactly these packets.
fn hear(server: &mut Server, player: Entity, expected: &[(i32, String)]) -> Result<()> {
    let started = Instant::now();
    loop {
        let heard = &server.app.world().resource::<Heard>().0;
        let found: Vec<_> = heard
            .iter()
            // Settings are checked by their effect on joining.
            .filter(|(from, id, _)| *from == player && *id != ClientSettingsC2s::ID)
            .map(|(_, id, data)| Ok((*id, printed(*id, data)?)))
            .collect::<Result<_>>()?;
        let matching = found.iter().zip(expected).all(|(a, b)| a == b);
        ensure!(
            matching && found.len() <= expected.len(),
            "expected {expected:#?}\nbut the game got {found:#?}"
        );
        if found.len() == expected.len() {
            return Ok(());
        }
        ensure!(
            started.elapsed() < PATIENCE,
            "the game only got {found:#?}\nof {expected:#?}"
        );
        server.tick();
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// Takes an item out of the own inventory.
fn click(server: &mut Server, peer: &mut Peer, player: Entity) -> Result<()> {
    let protocol = peer.protocol;
    let table = peer.table;
    let sword = ItemStack::new(ItemKind::WoodenSword, 1, None);
    server
        .app
        .world_mut()
        .get_mut::<Inventory>(player)
        .context("no inventory")?
        .set_slot(36, sword.clone());
    server.tick();
    server.tick();
    // The revision that came with the slot.
    let mut revision = 0;
    loop {
        let (id, data) = peer.receive(server)?;
        if id == table.clientbound[Out::SetSlot as usize] {
            let mut body = Body(&data);
            body.u8()?;
            if protocol >= V1_17_1 {
                revision = body.var()?;
            }
            if body.i16()? == 36 {
                break;
            }
        }
    }
    // Before 1.17.1 clients send no revision and the adapter fills it in.
    if protocol < V1_17_1 {
        revision = server
            .app
            .world()
            .get::<valence::inventory::ClientInventoryState>(player)
            .context("no inventory state")?
            .state_id()
            .0;
    }
    server.app.world_mut().resource_mut::<Heard>().0.clear();
    let empty = |out: &mut Vec<u8>| {
        if protocol < V1_13_2 {
            (-1i16).encode(out)
        } else {
            false.encode(out) // Also a count of zero, and an absent hash.
        }
    };
    peer.send(table.serverbound[In::Click as usize], |out| {
        0u8.encode(&mut *out)?; // The player's own window.
        if protocol >= V1_17_1 {
            VarInt(revision).encode(&mut *out)?;
        }
        36i16.encode(&mut *out)?;
        0i8.encode(&mut *out)?; // Left button.
        if protocol < V1_17 {
            7i16.encode(&mut *out)?; // Transaction.
        }
        VarInt(0).encode(&mut *out)?; // A plain click.
        if protocol >= V1_17 {
            VarInt(0).encode(&mut *out)?; // No predicted changes.
        }
        empty(out)
    })?;
    hear(
        server,
        player,
        &[said(&ClickSlotC2s {
            window_id: 0,
            state_id: VarInt(revision),
            slot_idx: 36,
            button: 0,
            mode: ClickMode::Click,
            slot_changes: Cow::Borrowed(&[SlotChange {
                idx: 36,
                stack: ItemStack::EMPTY,
            }]),
            carried_item: sword,
        })],
    )?;
    let answers = peer.flush(server, player)?;
    ensure!(
        protocol >= V1_17 || answers.iter().any(|line| line == "transaction 0 7 true"),
        "the click was not confirmed: {answers:?}"
    );
    Ok(())
}

/// Moves to an arena, whose chunks hold beds.
fn arena(server: &mut Server, peer: &mut Peer, player: Entity) -> Result<()> {
    let protocol = peer.protocol;
    let layer = crate::game::matches::create(server.app.world_mut(), Mode::ALL[0]);
    let game = server.app.world().get::<crate::game::matches::Match>(layer);
    let spawn = game.context("match")?.base(0).spawn;
    let world = server.app.world_mut();
    world.get_mut::<EntityLayerId>(player).context("layer")?.0 = layer;
    world
        .get_mut::<VisibleChunkLayer>(player)
        .context("chunk layer")?
        .0 = layer;
    let mut visible = world
        .get_mut::<VisibleEntityLayers>(player)
        .context("entity layers")?;
    visible.0.clear();
    visible.0.insert(layer);
    world
        .get_mut::<Position>(player)
        .context("position")?
        .set(spawn);
    peer.seen.states.clear();
    peer.seen.beds.clear();
    peer.seen.chunks = 0;
    peer.seen.lights = 0;
    for _ in 0..3 {
        server.tick();
    }
    peer.flush(server, player)?;
    check_world(peer)?;
    ensure!(peer.seen.chunks > 0, "no arena chunks");
    // Bed states differ by facing and part, and lie north of each other.
    let block = BlockState::RED_BED.set(PropName::Facing, PropValue::North);
    for part in [PropValue::Head, PropValue::Foot] {
        let state = if protocol < V1_13 {
            // Bed, facing north (2), plus 8 for the head.
            (26 << 4) | 2 | i32::from(part == PropValue::Head) << 3
        } else {
            world::state_id(peer.table, block.set(PropName::Part, part))
        };
        ensure!(
            peer.seen.states.contains(&state),
            "no bed state {state} in the arena: {:?}",
            peer.seen.states
        );
    }
    // 1.12 turned beds into block entities, until 26.2 made them blocks again.
    let entities = protocol >= V1_12 && since(known::BED, protocol.max(V1_18)) >= 0;
    ensure!(
        peer.seen.beds.is_empty() != entities,
        "{} bed entities",
        peer.seen.beds.len()
    );
    Ok(())
}

fn play(server: &mut Server, table: &'static Table) -> Result<()> {
    status(server, table).context("status")?;
    let name = format!("p{}", table.protocol);
    let mut peer = Peer::connect(server.address, table, 2)?;
    let player = join(server, &mut peer, &name).context("join")?;
    let teleports = peer.teleports.clone();
    translations(server, &mut peer, player).context("clientbound")?;
    serverbound(server, &mut peer, player, &teleports).context("serverbound")?;
    extra::overlays(server, &mut peer, player).context("overlays")?;
    arena(server, &mut peer, player).context("arena")?;
    server.send(
        player,
        &DisconnectS2c {
            reason: Cow::Owned("Goodbye".into_text()),
        },
    )?;
    let mut after = peer.flush_until(server, "kicked Goodbye")?;
    // The characters nearby may turn to the player at any moment.
    after.retain(|line| !line.starts_with("look ") && !line.starts_with("head "));
    ensure!(after.is_empty(), "unexpected packets: {after:?}");
    // Answers the keep-alive from earlier. The game never asked for it itself,
    // so this comes last: it makes the game drop the player.
    server.app.world_mut().resource_mut::<Heard>().0.clear();
    peer.send(since(known::PONG, table.protocol), |out| {
        if table.protocol < V1_12_2 {
            VarInt(77).encode(out)
        } else {
            77u64.encode(out)
        }
    })?;
    hear(server, player, &[said(&KeepAliveC2s { id: 77 })]).context("keep-alive")?;
    drop(peer);
    let started = Instant::now();
    while server.player(&name).is_some() {
        ensure!(started.elapsed() < PATIENCE, "the player stays in the game");
        server.tick();
        std::thread::sleep(Duration::from_micros(200));
    }
    Ok(())
}

impl Peer {
    fn flush_until(&mut self, server: &mut Server, last: &str) -> Result<Vec<String>> {
        let mut said = Vec::new();
        loop {
            let (_, line) = self.next(server)?;
            if line == last {
                return Ok(said);
            }
            said.push(line);
        }
    }
}

#[test]
fn every_release_joins_plays_and_leaves() {
    let mut server = Server::start().unwrap();
    let mut failures = Vec::new();
    for table in Table::all() {
        if let Err(error) = play(&mut server, table) {
            failures.push(format!(
                "protocol {} ({}): {error:#}",
                table.protocol, table.releases[0]
            ));
        }
        // A player left over from a failure would confuse the next release.
        let name = format!("p{}", table.protocol);
        let started = Instant::now();
        while server.player(&name).is_some() && started.elapsed() < PATIENCE {
            server.tick();
            std::thread::sleep(Duration::from_micros(200));
        }
    }
    assert!(
        failures.is_empty(),
        "{} releases failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The releases in which the game or the adapter uses a packet, or Minecraft has
/// it at all.
fn has_clientbound(packet: Out, protocol: i32) -> bool {
    match packet {
        // 1.19 split chat into signed player messages and system messages.
        Out::Chat => protocol < V1_19,
        Out::SystemChat => protocol >= V1_19,
        // Until 1.17 the action bar is a chat position.
        Out::ActionBar => protocol >= V1_17,
        // Light came with the chunk until 1.14.
        Out::Light => protocol >= V1_14,
        // 1.14.4 has an older acknowledgement, which the adapter leaves alone.
        Out::Acknowledge => protocol >= 498,
        // Older releases set the cursor with a slot update.
        Out::SetCursor | Out::PositionSync => protocol >= V1_21_2,
        // Gone with the revisions of 1.17.
        Out::Transaction => protocol < V1_17,
        Out::ResetScore => protocol >= V1_20_3,
        Out::SpawnMob => protocol < V1_19,
        Out::SpawnPlayer => protocol < V1_20_2,
        Out::Swing => protocol >= V26_3,
        Out::Damage | Out::HurtAnimation => protocol >= V1_19_4,
        Out::PlayerRemove => protocol >= V1_19_3,
        // 1.13 introduced the command tree and tags.
        Out::Commands | Out::Tags => protocol >= V1_13,
        // Until 1.17 one packet did all of a title.
        Out::OldTitle => protocol < V1_17,
        Out::Title | Out::Subtitle | Out::TitleTimes | Out::ClearTitles => protocol >= V1_17,
        // Lightning became an entity like any other in 1.16.
        Out::SpawnGlobal => protocol < V1_16,
        Out::ViewPosition | Out::ViewDistance => protocol >= V1_14,
        Out::SimulationDistance => protocol >= V1_18,
        // The configuration phase, and its known packs.
        Out::ConfigRegistry
        | Out::ConfigFeatures
        | Out::ConfigTags
        | Out::ConfigFinish
        | Out::ConfigPayload => protocol >= V1_20_2,
        Out::ConfigPacks => protocol >= V1_20_5,
        _ => true,
    }
}

fn has_serverbound(packet: In, protocol: i32) -> bool {
    match packet {
        In::ChatCommand => protocol >= V1_19,
        In::SignedChatCommand => protocol >= V1_20_5,
        // Attacking left the interaction packet.
        In::Attack => protocol >= V26_1,
        // Before 1.21.2 this only steered vehicles, which Rustbed has none of.
        In::Input => protocol >= V1_21_2,
        In::ConfigSettings | In::ConfigFinish => protocol >= V1_20_2,
        In::ConfigPacks => protocol >= V1_20_5,
        _ => true,
    }
}

#[test]
fn every_packet_has_an_id_in_the_releases_that_have_it() {
    assert_eq!(Table::all().len(), 50);
    for table in Table::all() {
        let protocol = table.protocol;
        assert_eq!(table.clientbound.len(), ALL_OUT.len());
        assert_eq!(table.serverbound.len(), IN.len());
        let mut taken = HashSet::new();
        for packet in ALL_OUT.iter().copied() {
            let found = table.clientbound(packet);
            if !has_clientbound(packet, protocol) {
                let error = found.expect_err(&format!("{protocol} has {packet:?}"));
                assert_eq!(
                    error.to_string(),
                    format!("protocol {protocol} has no {packet:?}")
                );
                continue;
            }
            let id = found.unwrap_or_else(|error| panic!("{error}"));
            let configuration = format!("{packet:?}").starts_with("Config");
            assert!(
                taken.insert((configuration, id)),
                "{protocol}: two packets use {id}, one of them {packet:?}"
            );
        }
        let mut taken = HashSet::new();
        for packet in IN.iter().copied() {
            let id = table.serverbound[packet as usize];
            assert_eq!(
                id >= 0,
                has_serverbound(packet, protocol),
                "{protocol}: serverbound {packet:?} is {id}"
            );
            if id < 0 {
                continue;
            }
            let configuration = format!("{packet:?}").starts_with("Config");
            assert!(
                taken.insert((configuration, id)),
                "{protocol}: two packets use {id}, one of them {packet:?}"
            );
            let looked_up = if configuration {
                table.configuration(id)
            } else {
                table.serverbound(id)
            };
            assert_eq!(looked_up, Some(packet), "{protocol}: lookup of {id}");
        }
        assert_eq!(table.serverbound(0x7000), None);
        assert_eq!(table.configuration(0x7000), None);
    }
}

/// -1 marks a missing packet in the tables, so a client that sends that number
/// must not be taken to mean the first packet its release lacks.
#[test]
fn a_negative_packet_id_means_nothing() {
    let failing: Vec<_> = Table::all()
        .iter()
        .filter_map(|table| {
            let found = table.serverbound(-1)?;
            Some((table.protocol, found))
        })
        .collect();
    assert!(failing.is_empty(), "-1 is read as {failing:?}");
}

#[test]
fn every_block_item_and_entity_has_an_id_in_every_release() {
    for table in std::iter::once(&OLDEST).chain(Table::all()) {
        let protocol = table.protocol;
        let ids = table.ids.get();
        assert_eq!(
            ids.states.len(),
            BlockState::max_raw() as usize + 1,
            "{protocol}"
        );
        assert_eq!(ids.items.len(), ItemKind::ALL.len(), "{protocol}");
        let blocks = if protocol < V1_13 {
            0
        } else {
            BlockKind::ALL.len()
        };
        assert_eq!(ids.blocks.len(), blocks, "{protocol}");
        // Air is nothing. Otherwise only a block that nothing bumps into may be
        // left out, for a release without anything like it.
        for raw in 0..=BlockState::max_raw() {
            let block = BlockState::from_raw(raw).unwrap();
            let sent = table.state(block);
            if block == BlockState::AIR {
                assert_eq!(sent, 0, "{protocol}: {block:?}");
            } else if block.is_air() {
                // Cave and void air have ids of their own since 1.13.
            } else if sent == 0 {
                // These are left out on purpose: a full block in their place
                // would be worse.
                let small = [
                    "amethyst_cluster",
                    "large_amethyst_bud",
                    "medium_amethyst_bud",
                    "small_amethyst_bud",
                    "pointed_dripstone",
                    "sea_pickle",
                    "sniffer_egg",
                    "turtle_egg",
                ];
                assert!(
                    block.collision_shapes().count() == 0
                        || small.contains(&block.to_kind().to_str()),
                    "{protocol}: {block:?} is sent as air"
                );
            }
        }
        for kind in ItemKind::ALL {
            let id = table.item(kind);
            assert_eq!(id == 0, kind == ItemKind::Air, "{protocol}: {kind:?}");
        }
    }
    for table in Table::all() {
        let protocol = table.protocol;
        for kind in ItemKind::ALL
            .into_iter()
            .filter(|kind| *kind != ItemKind::Air)
        {
            let mut out = Vec::new();
            items::stack(table, &ItemStack::new(kind, 1, None), &mut out).unwrap();
            let mut empty = Vec::new();
            items::stack(table, &ItemStack::EMPTY, &mut empty).unwrap();
            assert_ne!(out, empty, "{protocol}: {kind:?} is sent as nothing");
        }

        // The adapter numbers entities itself before 1.13.
        let expected = if protocol < V1_13 { 0 } else { 17 };
        assert_eq!(table.entities.len(), expected, "{protocol}: entities");
        assert!(
            table.entities.iter().skip(1).all(|id| *id >= 0),
            "{protocol}: entities"
        );

        let component = table.components.first().copied().unwrap_or(-1);
        let attack = table.attributes.first().copied().unwrap_or(-1);
        for (name, id, from, until) in [
            ("custom_name", component, V1_20_5, i32::MAX),
            ("attack_speed", attack, V1_20_5, i32::MAX),
            ("string_parser", table.string_parser, V1_19, i32::MAX),
            // Beds are drawn as blocks before 1.18 names them, and after 26.1.
            ("bed_entity", table.bed_entity, V1_18, V26_2),
            ("plains", table.plains, 0, i32::MAX),
        ] {
            let needed = (from..until).contains(&protocol);
            assert_eq!(id >= 0, needed, "{protocol}: {name} is {id}");
        }
        if protocol >= V1_19_4 {
            assert!(table.player_attack >= 0, "{protocol}: player_attack");
        }
        assert_eq!(table.registries.is_empty(), protocol < V1_16, "{protocol}");
    }
}

/// 26.4 names parsers by registry entry and no longer says what kind of string
/// follows, so the single word of `/kick <player>` has its own parser.
#[test]
fn a_players_name_is_a_single_word() {
    // `minecraft:word` in the command argument type registry of 26.4 and 26.4.1.
    const WORD: i32 = 62;
    let failing: Vec<_> = Table::all()
        .iter()
        .filter(|table| table.protocol >= V26_4 && table.string_parser != WORD)
        .map(|table| (table.protocol, table.string_parser))
        .collect();
    assert!(
        failing.is_empty(),
        "protocols and parsers, expected {WORD}: {failing:?}"
    );
}
