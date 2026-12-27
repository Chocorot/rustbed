//! Two clients of different releases in one match. Each keeps what a real
//! client would know about the other, and has to agree with the game.

use valence::entity::egg::EggEntityBundle;
use valence::entity::ender_dragon::EnderDragonEntityBundle;
use valence::entity::entity::Flags;
use valence::entity::firework_rocket::FireworkRocketEntityBundle;
use valence::entity::iron_golem::IronGolemEntityBundle;
use valence::entity::lightning::LightningEntityBundle;
use valence::entity::silverfish::SilverfishEntityBundle;
use valence::entity::tnt::TntEntityBundle;
use valence::entity::{EntityId, EntityLayerId};
use valence::equipment::Equipment;
use valence::protocol::status_effects::StatusEffect;

use crate::config::Gameplay;
use crate::game::effects::ApplyEffect;
use crate::game::lobby::NewLobby;
use crate::game::matches::Match;
use crate::game::player::Player;
use crate::game::projectiles::Flight;
use crate::maps::Lobby;

use super::*;

const OLD: i32 = 47;

/// A client with the behavior that a bare protocol script lacks: it answers
/// teleports, forgets its position at a respawn, and keeps reporting where it
/// believes it is.
struct Peep {
    name: String,
    protocol: i32,
    new: Option<Box<Peer>>,
    old: Option<Old>,
    entity: Entity,
    position: [f64; 3],
    /// The tab entries it holds: name, whether listed, and what is shown.
    tab: HashMap<Uuid, (String, bool, String)>,
    /// The teams it holds, with their members.
    teams: HashMap<String, BTreeSet<String>>,
    /// The players this client draws, by number.
    bodies: HashMap<i32, [f64; 3]>,
    /// Every entity this client has, by number.
    shown: BTreeSet<i32>,
    /// What those wear or hold: whether each slot is in use.
    worn: HashMap<(i32, i32), bool>,
    /// Whether those burn, sneak or are invisible.
    flags: HashMap<i32, u8>,
    /// The game modes in the tab list.
    modes: HashMap<Uuid, i32>,
    /// The open container and its slots, with those of the player.
    window: Option<(i32, i32)>,
    /// Everything about players, for the message of a failure.
    log: Vec<String>,
}

/// The connection of a 1.8 client, which the version tables do not cover.
struct Old {
    stream: TcpStream,
    decoder: PacketDecoder,
    encoder: PacketEncoder,
}

/// What a packet is about, for those whose body a `Peep` reads itself.
#[derive(Clone, Copy)]
enum About {
    Tab,
    TabRemove,
    Spawn,
    Other,
}

fn poll(stream: &mut TcpStream, decoder: &mut PacketDecoder) -> Result<()> {
    let mut buffer = [0; 1 << 16];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => bail!("server closed the connection"),
            Ok(length) => decoder.queue_slice(&buffer[..length]),
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
}

fn fixed(body: &mut Body) -> Result<[f64; 3]> {
    Ok([body.i32()?, body.i32()?, body.i32()?].map(|value| f64::from(value) / 32.0))
}

impl Old {
    fn login(server: &mut Server, name: &str) -> Result<Self> {
        let stream = TcpStream::connect(server.address)?;
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        let mut old = Self {
            stream,
            decoder: PacketDecoder::new(),
            encoder: PacketEncoder::new(),
        };
        let port = server.address.port();
        old.send(0, |out| {
            VarInt(OLD).encode(&mut *out)?;
            "127.0.0.1".encode(&mut *out)?;
            port.encode(&mut *out)?;
            VarInt(2).encode(out)
        })?;
        old.send(0, |out| name.encode(out))?;
        let started = Instant::now();
        loop {
            ensure!(started.elapsed() < PATIENCE, "1.8 login timed out");
            poll(&mut old.stream, &mut old.decoder)?;
            match old.decoder.try_next_packet()? {
                Some(packet) if packet.id == 3 => {
                    let threshold = CompressionThreshold(Body(&packet.body).var()?);
                    old.decoder.set_compression(threshold);
                    old.encoder.set_compression(threshold);
                }
                Some(packet) => {
                    ensure!(packet.id == 2, "1.8 login packet {}", packet.id);
                    old.send(0x15, |out| {
                        "en_US".encode(&mut *out)?;
                        8i8.encode(&mut *out)?;
                        0u8.encode(&mut *out)?;
                        true.encode(&mut *out)?;
                        0x7fu8.encode(out)
                    })?;
                    return Ok(old);
                }
                None => {
                    server.tick();
                    std::thread::sleep(Duration::from_micros(200));
                }
            }
        }
    }

    fn send(&mut self, id: i32, body: impl FnOnce(&mut Vec<u8>) -> Result<()>) -> Result<()> {
        frame(&mut self.encoder, id, body)?;
        Ok(self.stream.write_all(&self.encoder.take())?)
    }

    /// The packets about players, in the words of `Peer::describe`.
    fn describe(&mut self, id: i32, body: &mut Body) -> Result<Vec<String>> {
        Ok(match id {
            0x07 => vec!["respawn".into()],
            0x08 => {
                let [x, y, z] = body.xyz()?;
                body.take(8)?;
                vec![format!("position {x} {y} {z} 0 0 flags {} #0", body.u8()?)]
            }
            0x0c => {
                let (id, _) = (body.var()?, body.get::<Uuid>()?);
                let [x, y, z] = fixed(body)?;
                vec![format!("spawn {id} player {x} {y} {z}")]
            }
            0x04 => {
                let (id, slot) = (body.var()?, body.i16()?);
                // The game counts the offhand, which 1.8 lacks.
                let slot = if slot == 0 { 0 } else { slot + 1 };
                vec![format!("equip {id} {slot}={}", stack(body)?)]
            }
            0x0e | 0x0f => {
                let (id, kind) = (body.var()?, body.u8()?);
                let [x, y, z] = fixed(body)?;
                vec![format!("spawn {id} #{kind} {x} {y} {z}")]
            }
            0x2d => {
                let id = body.u8()?;
                body.string()?;
                body.string()?;
                vec![format!("open {id} title x{}", body.u8()?)]
            }
            0x2f => {
                let (window, slot) = (body.i8()?, body.i16()?);
                vec![format!("slot {window}/{slot} {}", stack(body)?)]
            }
            0x2c => vec![format!("bolt {}", body.var()?)],
            0x1c => {
                let id = body.var()?;
                let mut flags = None;
                loop {
                    let head = body.u8()?;
                    if head == 127 {
                        break;
                    }
                    match head >> 5 {
                        0 => {
                            let value = body.u8()?;
                            flags = if head == 0 { Some(value) } else { flags };
                        }
                        2 => drop(body.i32()?),
                        3 => drop(body.f32()?),
                        4 => drop(body.string()?),
                        5 => drop(stack(body)?),
                        kind => bail!("metadata type {kind}"),
                    }
                }
                body.done()?;
                match flags {
                    Some(flags) => vec![format!("meta {id} [flags={flags}]")],
                    None => Vec::new(),
                }
            }
            0x32 => {
                let (window, action) = (body.u8()?, body.i16()?);
                vec![format!("transaction {window} {action} {}", body.bool()?)]
            }
            0x18 => {
                let id = body.var()?;
                let [x, y, z] = fixed(body)?;
                vec![format!("teleport {id} {x} {y} {z} 0 0")]
            }
            0x13 => {
                let ids: Vec<_> = (0..body.count()?)
                    .map(|_| body.var())
                    .collect::<Result<_>>()?;
                vec![format!("destroy {ids:?}")]
            }
            0x3e => {
                let name = body.string()?;
                let mode = body.i8()?;
                if matches!(mode, 0 | 2) {
                    for _ in 0..3 {
                        body.string()?;
                    }
                    body.u8()?; // Flags.
                    body.string()?; // Visibility.
                    body.i8()?; // Color.
                }
                let mut members = Vec::new();
                if matches!(mode, 0 | 3 | 4) {
                    for _ in 0..body.count()? {
                        members.push(body.string()?);
                    }
                }
                vec![format!("team {name} {mode} {members:?}")]
            }
            _ => Vec::new(),
        })
    }
}

/// A stack of 1.8, in the words of `Peer::slot`.
fn stack(body: &mut Body) -> Result<String> {
    let id = body.i16()?;
    if id == -1 {
        return Ok("empty".into());
    }
    body.take(3)?; // Count and damage.
    body.named_nbt()?;
    Ok(format!("{id}"))
}

fn numbers<T: std::str::FromStr>(line: &str) -> Vec<T> {
    line.split(|c: char| c.is_whitespace() || "[],#".contains(c))
        .filter_map(|word| word.parse().ok())
        .collect()
}

impl Peep {
    fn join(server: &mut Server, protocol: i32, name: &str) -> Result<Self> {
        let (mut new, mut old) = (None, None);
        if protocol == OLD {
            old = Some(Old::login(server, name)?);
        } else {
            let table = Table::find(protocol).context("unknown release")?;
            let mut peer = Box::new(Peer::connect(server.address, table, 2)?);
            peer.lenient = true;
            peer.login(server, name, true)?;
            if protocol < V1_20_2 {
                peer.settings(table.serverbound[In::Settings as usize])?;
            }
            new = Some(peer);
        }
        let started = Instant::now();
        let entity = loop {
            server.tick();
            if let Some(entity) = server.player(name) {
                break entity;
            }
            ensure!(started.elapsed() < PATIENCE, "{name} never joined");
            std::thread::sleep(Duration::from_micros(200));
        };
        Ok(Self {
            name: name.into(),
            protocol,
            new,
            old,
            entity,
            position: [0.0; 3],
            tab: HashMap::new(),
            teams: HashMap::new(),
            bodies: HashMap::new(),
            shown: BTreeSet::new(),
            worn: HashMap::new(),
            flags: HashMap::new(),
            modes: HashMap::new(),
            window: None,
            log: Vec::new(),
        })
    }

    fn command(&mut self, command: &str) -> Result<()> {
        if let Some(old) = &mut self.old {
            return old.send(0x01, |out| format!("/{command}").encode(out));
        }
        let peer = self.new.as_mut().unwrap();
        let modern = peer.protocol >= V1_19;
        let packet = if modern { In::ChatCommand } else { In::Chat };
        peer.send(peer.table.serverbound[packet as usize], |out| {
            if modern {
                command.encode(out)
            } else {
                format!("/{command}").encode(out)
            }
        })
    }

    /// Reports the position with the look, as an answer to a teleport.
    fn report(&mut self) -> Result<()> {
        let [x, y, z] = self.position;
        let write = |out: &mut Vec<u8>| {
            DVec3::new(x, y, z).encode(&mut *out)?;
            [0f32, 0f32].encode(&mut *out)?;
            true.encode(out)
        };
        if let Some(old) = &mut self.old {
            return old.send(0x06, write);
        }
        let peer = self.new.as_mut().unwrap();
        peer.send(peer.table.serverbound[In::PositionLook as usize], write)
    }

    fn send(
        &mut self,
        old: i32,
        new: In,
        body: impl FnOnce(i32, &mut Vec<u8>) -> Result<()>,
    ) -> Result<()> {
        let protocol = self.protocol;
        if let Some(client) = &mut self.old {
            return client.send(old, |out| body(protocol, out));
        }
        let peer = self.new.as_mut().unwrap();
        peer.send(peer.table.serverbound[new as usize], |out| {
            body(protocol, out)
        })
    }

    fn hold(&mut self, slot: i16) -> Result<()> {
        self.send(0x09, In::HeldSlot, |_, out| slot.encode(out))
    }

    /// Uses what is in the main hand, with nothing in reach.
    fn use_item(&mut self) -> Result<()> {
        self.send(0x08, In::UseItem, |protocol, out| {
            if protocol == OLD {
                (-1i64).encode(&mut *out)?;
                255u8.encode(&mut *out)?;
                (-1i16).encode(&mut *out)?;
                return [0u8; 3].encode(out);
            }
            VarInt(0).encode(&mut *out)?;
            if protocol >= V1_19 {
                VarInt(1).encode(&mut *out)?;
            }
            if protocol >= V1_21 {
                [0f32, 0.0].encode(out)?;
            }
            Ok(())
        })
    }

    /// Lets go of a bow, or drops one of what is held.
    fn act(&mut self, action: i32) -> Result<()> {
        self.send(0x07, In::Dig, |protocol, out| {
            // 26.3 added an action at 1, and 26.4 another at 7.
            let action = action + i32::from(protocol >= V26_3);
            VarInt(action).encode(&mut *out)?;
            0i64.encode(&mut *out)?;
            0u8.encode(&mut *out)?;
            if protocol >= V1_19 {
                VarInt(2).encode(out)?;
            }
            Ok(())
        })
    }

    fn close(&mut self, window: u8) -> Result<()> {
        self.send(0x0d, In::CloseWindow, |_, out| window.encode(out))
    }

    fn see(&mut self, line: &str) -> Result<()> {
        let rest = line.split_once(' ').map_or("", |(_, rest)| rest);
        self.keep(line, rest)?;
        match line.split(' ').next().unwrap_or_default() {
            "respawn" => {
                // A new body at the origin, until the next teleport.
                self.position = [0.0; 3];
            }
            "position" => {
                let found: Vec<f64> = numbers(rest);
                let flags = found[5] as i32;
                for axis in 0..3 {
                    let kept = if flags & 1 << axis == 0 {
                        0.0
                    } else {
                        self.position[axis]
                    };
                    self.position[axis] = kept + found[axis];
                }
                if let Some(peer) = &mut self.new {
                    let confirm = peer.table.serverbound[In::ConfirmTeleport as usize];
                    let id = found[6] as i32;
                    peer.send(confirm, |out| VarInt(id).encode(out))?;
                }
                self.report()?;
            }
            "team" => self.team(line)?,
            "spawn" if line.contains(" player ") => {
                let found: Vec<f64> = numbers(rest);
                self.bodies
                    .insert(found[0] as i32, [found[1], found[2], found[3]]);
            }
            "move" => {
                let found: Vec<f64> = numbers(rest);
                if let Some(body) = self.bodies.get_mut(&(found[0] as i32)) {
                    for axis in 0..3 {
                        body[axis] += found[axis + 1] / 4096.0;
                    }
                }
            }
            "teleport" => {
                let found: Vec<f64> = numbers(rest);
                if let Some(body) = self.bodies.get_mut(&(found[0] as i32)) {
                    *body = [found[1], found[2], found[3]];
                }
            }
            "destroy" => {
                for id in numbers::<i32>(rest) {
                    self.bodies.remove(&id);
                }
            }
            _ => return Ok(()),
        }
        if !line.starts_with("spawn") || line.contains(" player ") {
            self.log.push(line.into());
        }
        Ok(())
    }

    /// Keeps the entities as a client does, and is stricter than one: nothing
    /// comes twice, or goes that was not there.
    fn keep(&mut self, line: &str, rest: &str) -> Result<()> {
        let id = || rest.split(' ').next().unwrap_or_default().parse::<i32>();
        match line.split(' ').next().unwrap_or_default() {
            "spawn" | "bolt" => {
                let id = id()?;
                // The lines that only one player sees count down from -1000.
                ensure!(self.shown.insert(id) || id < 0, "spawned twice: {line}");
                self.worn.retain(|(known, _), _| *known != id);
                self.flags.remove(&id);
            }
            "destroy" => {
                for id in numbers::<i32>(rest) {
                    ensure!(self.shown.remove(&id), "never spawned: {line}");
                }
            }
            "open" => {
                let size = rest.rsplit('x').next().unwrap_or_default();
                self.window = Some((id()?, size.parse::<i32>()? + 36));
            }
            "slot" => {
                let place = rest.split(' ').next().unwrap_or_default();
                let (window, slot) = place.split_once('/').context("a slot")?;
                let (window, slot): (i32, i32) = (window.parse()?, slot.parse()?);
                let size = match self.window {
                    Some((open, size)) if window == open => size,
                    _ if window == 0 => 46 - i32::from(self.protocol == OLD),
                    _ => 0,
                };
                // A client throws an error over it, and is gone.
                ensure!(slot < size, "a slot its window lacks: {line}");
            }
            "equip" => {
                let id = id()?;
                for part in rest.split(' ').skip(1) {
                    let Some((slot, item)) = part.split_once('=') else {
                        continue;
                    };
                    if let Ok(slot) = slot.parse() {
                        self.worn.insert((id, slot), !item.starts_with("empty"));
                    }
                }
            }
            "meta" => {
                if let Some((_, flags)) = rest.split_once("flags=") {
                    let flags = flags.split([',', ']']).next().unwrap_or_default();
                    self.flags.insert(id()?, flags.parse()?);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Compares the entities this client has with those of the game.
    fn agrees(&self, server: &mut Server) -> Result<()> {
        let world = server.app.world_mut();
        let layers = world
            .get::<VisibleEntityLayers>(self.entity)
            .context("gone")?
            .0
            .clone();
        let here = world.get::<Position>(self.entity).context("gone")?.0;
        let mut entities = world.query_filtered::<(
            Entity,
            &EntityId,
            &EntityLayerId,
            &Position,
            &EntityKind,
        ), Without<Despawned>>();
        let mut real = HashMap::new();
        for (entity, id, layer, position, kind) in entities.iter(world) {
            if entity == self.entity || !layers.contains(&layer.0) {
                continue;
            }
            real.insert(id.get(), entity);
            ensure!(
                self.shown.contains(&id.get()) || position.0.distance(here) > 24.0,
                "{} lacks {kind:?} {} at {}",
                self.protocol,
                id.get(),
                position.0
            );
        }
        for id in self.shown.iter().filter(|id| **id >= 0) {
            ensure!(
                real.contains_key(id),
                "{} still has {id}, which is gone",
                self.protocol
            );
        }
        Ok(())
    }

    /// Keeps the teams as a client does, and fails where one would.
    fn team(&mut self, line: &str) -> Result<()> {
        let mut words = line.split(' ').skip(1);
        let name = words.next().context("team name")?.to_owned();
        let mode = words.next().context("team mode")?;
        let members = line.rfind('[').map_or("", |at| &line[at..]);
        let members = members.split('"').skip(1).step_by(2).map(str::to_owned);
        let known = self.teams.contains_key(&name);
        ensure!(known != (mode == "0"), "{}: {line}", self.name);
        match mode {
            "0" | "3" => {
                let members: Vec<String> = members.collect();
                for team in self.teams.values_mut() {
                    team.retain(|member| !members.contains(member));
                }
                self.teams.entry(name).or_default().extend(members);
            }
            "1" => {
                self.teams.remove(&name);
            }
            "4" => {
                let team = self.teams.get_mut(&name).context("no team")?;
                for member in members {
                    ensure!(team.remove(&member), "{member} is not in {name}");
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The tab entries, as the release of this client writes them.
    fn entries(&mut self, body: &mut Body) -> Result<()> {
        let protocol = self.protocol;
        if protocol < V1_19_3 {
            let action = body.var()?;
            for _ in 0..body.count()? {
                let uuid = body.get::<Uuid>()?;
                match action {
                    0 => {
                        let name = body.string()?;
                        ensure!(body.count()? == 0, "offline players have no skin");
                        self.modes.insert(uuid, body.var()?);
                        body.var()?;
                        let mut shown = String::new();
                        if body.bool()? {
                            shown = body.string()?;
                        }
                        if protocol >= V1_19 {
                            body.bool()?; // Chat key.
                        }
                        self.tab.insert(uuid, (name, true, shown));
                    }
                    1 => {
                        self.modes.insert(uuid, body.var()?);
                    }
                    2 => {
                        body.var()?;
                    }
                    3 => {
                        if body.bool()? {
                            let shown = body.string()?;
                            self.tab.get_mut(&uuid).context("unknown entry")?.2 = shown;
                        }
                    }
                    4 => {
                        self.tab.remove(&uuid);
                    }
                    other => bail!("player list action {other}"),
                }
            }
            return Ok(());
        }
        let actions = body.u8()?;
        let peer = self.new.as_ref().context("a new release")?;
        for _ in 0..body.count()? {
            let uuid = body.get::<Uuid>()?;
            if actions & 1 != 0 {
                let name = body.string()?;
                ensure!(body.count()? == 0, "offline players have no skin");
                self.tab.insert(uuid, (name, false, String::new()));
            }
            let entry = self.tab.get_mut(&uuid).context("unknown entry")?;
            if actions & 2 != 0 {
                body.bool()?;
            }
            if actions & 4 != 0 {
                self.modes.insert(uuid, body.var()?);
            }
            if actions & 8 != 0 {
                entry.1 = body.bool()?;
            }
            if actions & 16 != 0 {
                body.var()?;
            }
            if actions & 32 != 0 && body.bool()? {
                entry.2 = peer.text(body)?;
            }
        }
        Ok(())
    }

    /// Handles what has arrived.
    fn update(&mut self) -> Result<()> {
        let mut arrived = Vec::new();
        if let Some(old) = &mut self.old {
            poll(&mut old.stream, &mut old.decoder)?;
            while let Some(packet) = old.decoder.try_next_packet()? {
                let about = match packet.id {
                    0x38 => About::Tab,
                    0x0c => About::Spawn,
                    _ => About::Other,
                };
                let lines = old.describe(packet.id, &mut Body(&packet.body))?;
                let line = lines.concat();
                arrived.push((about, packet.body.to_vec(), line));
            }
        } else if let Some(peer) = &mut self.new {
            poll(&mut peer.stream, &mut peer.decoder)?;
            while let Some(packet) = peer.decoder.try_next_packet()? {
                let (kind, line) = peer.read(packet.id, &packet.body)?;
                let about = match kind {
                    Out::PlayerInfo => About::Tab,
                    Out::PlayerRemove => About::TabRemove,
                    _ if line.starts_with("spawn ") && line.contains(" player ") => About::Spawn,
                    _ => About::Other,
                };
                arrived.push((about, packet.body.to_vec(), line));
            }
        }
        // One update is one tick of the client.
        let mut left = Vec::new();
        for (about, data, line) in arrived {
            if self.protocol < V1_14 {
                if line.starts_with("destroy ") {
                    left.extend(numbers::<i32>(&line));
                } else if let Some(rest) = line.strip_prefix("spawn ") {
                    let id = numbers::<i32>(rest)[0];
                    ensure!(!left.contains(&id), "{id} is shown again within a tick");
                } else if line.starts_with("transaction ") && line.ends_with("false") {
                    let number = numbers::<i16>(&line)[1];
                    let answer = |out: &mut Vec<u8>| {
                        0i8.encode(&mut *out)?;
                        number.encode(&mut *out)?;
                        true.encode(out)
                    };
                    if let Some(old) = &mut self.old {
                        old.send(0x0f, answer)?;
                    } else if let Some(peer) = &mut self.new {
                        let (_, id, ..) = peer.table.ticks().context("no such packet")?;
                        peer.send(id, answer)?;
                    }
                }
            }
            let mut body = Body(&data);
            match about {
                About::Tab => self.entries(&mut body)?,
                About::TabRemove => {
                    for _ in 0..body.count()? {
                        self.tab.remove(&body.get::<Uuid>()?);
                    }
                }
                // The real client crashes without a tab entry.
                About::Spawn => {
                    body.var()?;
                    let uuid = body.get::<Uuid>()?;
                    ensure!(self.tab.contains_key(&uuid), "spawn without a tab entry");
                }
                About::Other => {}
            }
            self.see(&line)?;
        }
        Ok(())
    }
}

/// The time between two ticks of a real server.
const TICK: Duration = Duration::from_millis(50);

/// Runs the game while both clients report their position, every `delay` ticks.
fn run(server: &mut Server, pair: &mut [Peep; 2], ticks: usize, delay: usize) -> Result<()> {
    for tick in 0..ticks {
        server.tick();
        if tick % delay == 0 {
            // Let the network threads pass the packets on.
            std::thread::sleep(Duration::from_micros(300));
            for peep in pair.iter_mut() {
                peep.update().with_context(|| peep.name.clone())?;
                peep.report()?;
            }
        }
    }
    Ok(())
}

fn check(server: &mut Server, pair: &mut [Peep; 2], delay: usize) -> Result<()> {
    // Long enough for the last packets to arrive, whatever the machine does.
    for _ in 0..4 {
        run(server, pair, 3, delay)?;
        std::thread::sleep(Duration::from_millis(1));
    }
    // Something may still be on its way, in either direction. The game goes on at
    // its usual pace meanwhile. What is lost never comes, however long this waits.
    let started = Instant::now();
    let mut ticked = started;
    loop {
        for peep in pair.iter_mut() {
            peep.update().with_context(|| peep.name.clone())?;
        }
        let agreed = compare(server, pair);
        if agreed.is_ok() || started.elapsed() > PATIENCE {
            return agreed;
        }
        if ticked.elapsed() >= TICK {
            ticked = Instant::now();
            run(server, pair, 1, 1)?;
        }
        std::thread::sleep(Duration::from_micros(500));
    }
}

/// Whether both clients show what the game has.
fn compare(server: &mut Server, pair: &[Peep; 2]) -> Result<()> {
    pair.iter().try_for_each(|peep| peep.agrees(server))?;
    for index in 0..2 {
        let (viewer, other) = (&pair[index], &pair[1 - index]);
        let world = server.app.world();
        let id = world.get::<EntityId>(other.entity).context("gone")?.get();
        let real = world.get::<Position>(other.entity).context("gone")?.0;
        let problem = |what: String| {
            anyhow!(
                "{} does not see {}: {what}\nlog of {}: {:#?}",
                viewer.protocol,
                other.protocol,
                viewer.name,
                &viewer.log[viewer.log.len().saturating_sub(25)..]
            )
        };
        let own = DVec3::from_array(other.position);
        ensure!(
            real.distance(own) < 0.1,
            problem(format!("the game has it at {real}, it is at {own}"))
        );
        let entry = viewer
            .tab
            .values()
            .find(|(name, listed, _)| *listed && *name == other.name);
        let Some((_, _, shown)) = entry else {
            return Err(problem("not listed".into()));
        };
        ensure!(
            shown.contains(&other.name),
            problem(format!("listed as {shown}"))
        );
        let uuid = viewer.tab.iter().find(|(_, entry)| entry.0 == other.name);
        let mode = uuid.and_then(|(uuid, _)| viewer.modes.get(uuid));
        let real_mode = *world.get::<GameMode>(other.entity).context("gone")? as i32;
        ensure!(
            mode == Some(&real_mode),
            problem(format!("listed in mode {mode:?}, not {real_mode}"))
        );
        let player = world.get::<Player>(other.entity).context("gone")?;
        let color = player.match_id.and_then(|id| {
            let game = world.get::<Match>(id)?;
            let color = game.base(player.team?).color.name();
            // Those who are out for good share a gray team.
            let out = player.life == crate::game::support::Life::Eliminated;
            Some(if out { "9out" } else { color })
        });
        let team = viewer
            .teams
            .iter()
            .find(|(_, members)| members.contains(&other.name))
            .map(|(team, _)| team.as_str());
        let right = match (team, color) {
            // The team of the invisible has a "~", and hides their names.
            (Some(team), Some(color)) => team.trim_end_matches('~').ends_with(color),
            (team, color) => team.is_none() && color.is_none(),
        };
        ensure!(
            right,
            problem(format!("in team {team:?}, not of color {color:?}"))
        );
        // The dead are on a layer that the living do not see.
        let layer = world.get::<EntityLayerId>(other.entity).context("gone")?.0;
        let layers = world.get::<VisibleEntityLayers>(viewer.entity);
        if !layers.context("gone")?.0.contains(&layer) {
            let hidden = !viewer.bodies.contains_key(&id);
            ensure!(hidden, problem("a ghost is seen".into()));
            continue;
        }
        let Some(body) = viewer.bodies.get(&id) else {
            return Err(problem("no body".into()));
        };
        let equipment = world.get::<Equipment>(other.entity).context("gone")?;
        for slot in [0, 2, 3, 4, 5] {
            let worn = viewer.worn.get(&(id, slot)).copied().unwrap_or(false);
            let real = !equipment.slot(slot as u8).is_empty();
            ensure!(
                worn == real,
                problem(format!("slot {slot} in use {worn}, not {real}"))
            );
        }
        let flags = viewer.flags.get(&id).copied().unwrap_or(0) & 0x21;
        let game = world.get::<Flags>(other.entity).context("gone")?.0 as u8 & 0x21;
        ensure!(
            flags == game,
            problem(format!("with flags {flags:#x}, not {game:#x}"))
        );
        let body = DVec3::from_array(*body);
        ensure!(
            body.distance(real) < 0.1,
            problem(format!("drawn at {body}, not {real}"))
        );
    }
    Ok(())
}

fn walk(server: &mut Server, pair: &mut [Peep; 2], delay: usize) -> Result<()> {
    for step in 0..10 {
        for (index, peep) in pair.iter_mut().enumerate() {
            peep.position[0] += if (step + index) % 4 < 2 { 0.2 } else { -0.15 };
            peep.position[2] += 0.1;
        }
        run(server, pair, 1, 1)?;
    }
    check(server, pair, delay)
}

fn give(server: &mut Server, player: Entity, slot: u16, item: ItemStack) -> Result<()> {
    let mut inventory = server
        .app
        .world_mut()
        .get_mut::<Inventory>(player)
        .context("gone")?;
    inventory.set_slot(slot, item);
    Ok(())
}

fn dyed(item: ItemKind) -> ItemStack {
    let mut display = Compound::new();
    display.insert("color", 0x00b0_2e26);
    let mut entry = Compound::new();
    entry.insert("id", "minecraft:protection");
    entry.insert("lvl", 2i16);
    let mut nbt = Compound::new();
    nbt.insert("display", display);
    nbt.insert("Enchantments", List::Compound(vec![entry]));
    ItemStack::new(item, 1, Some(nbt))
}

/// Runs until everything thrown has landed.
fn land(server: &mut Server, pair: &mut [Peep; 2], delay: usize) -> Result<()> {
    for _ in 0..40 {
        run(server, pair, 6, delay)?;
        let world = server.app.world_mut();
        let mut flights = world.query_filtered::<&Flight, Without<Despawned>>();
        if flights.iter(world).all(|flight| flight.stuck.is_some()) {
            return Ok(());
        }
    }
    bail!("something flies on")
}

/// What a match offers beyond walking: gear, a shop window, things to throw,
/// a bow, effects and creatures.
fn use_everything(
    server: &mut Server,
    pair: &mut [Peep; 2],
    who: usize,
    delay: usize,
) -> Result<()> {
    let entity = pair[who].entity;
    for (slot, item) in [
        (5, ItemKind::LeatherHelmet),
        (6, ItemKind::LeatherChestplate),
        (7, ItemKind::DiamondLeggings),
        (8, ItemKind::DiamondBoots),
    ] {
        give(server, entity, slot, dyed(item))?;
    }
    run(server, pair, 3, delay)?;
    check(server, pair, delay).context("in armor")?;

    // Every use of an item counts once, whatever way a release asks for it.
    pair[who].hold(2)?;
    for item in [
        ItemKind::Egg,
        ItemKind::Snowball,
        ItemKind::EnderPearl,
        ItemKind::FireCharge,
    ] {
        give(server, entity, 38, ItemStack::new(item, 3, None))?;
        run(server, pair, 3, delay)?;
        pair[who].use_item()?;
        run(server, pair, 6, delay)?;
        let world = server.app.world_mut();
        let left = world
            .get::<Inventory>(entity)
            .context("gone")?
            .slot(38)
            .count;
        ensure!(left == 2, "{item:?}: {left} of 3 are left");
        land(server, pair, delay).with_context(|| format!("{item:?}"))?;
        world_of(server, entity)?.health = 20.0;
        check(server, pair, delay).with_context(|| format!("after {item:?}"))?;
    }

    give(server, entity, 38, ItemStack::new(ItemKind::Bow, 1, None))?;
    give(server, entity, 20, ItemStack::new(ItemKind::Arrow, 5, None))?;
    run(server, pair, 3, delay)?;
    pair[who].use_item()?;
    run(server, pair, 25, delay)?;
    pair[who].act(5)?;
    run(server, pair, 4, delay)?;
    let left = server
        .app
        .world()
        .get::<Inventory>(entity)
        .context("gone")?
        .slot(20)
        .count;
    ensure!(left == 4, "{left} of 5 arrows are left");
    land(server, pair, delay).context("arrow")?;
    check(server, pair, delay).context("after a shot")?;

    // One of three is dropped, and picked up again or not.
    give(
        server,
        entity,
        38,
        ItemStack::new(ItemKind::GoldIngot, 3, None),
    )?;
    run(server, pair, 3, delay)?;
    pair[who].act(4)?;
    run(server, pair, 8, delay)?;
    check(server, pair, delay).context("after a drop")?;

    // The shield comes and goes while a window is open.
    let world = server.app.world_mut();
    let window = world.spawn(Inventory::new(InventoryKind::Generic9x3)).id();
    world.entity_mut(entity).insert(OpenInventory::new(window));
    run(server, pair, 3, delay)?;
    // A busy machine may take longer than those ticks to pass it on.
    let started = Instant::now();
    while pair[who].window.is_none() && started.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_micros(500));
        pair[who].update()?;
    }
    let (id, _) = pair[who].window.context("no window")?;
    for item in [ItemKind::Shield, ItemKind::Air] {
        give(server, entity, 45, ItemStack::new(item, 1, None))?;
        run(server, pair, 3, delay)?;
    }
    pair[who].close(id as u8)?;
    run(server, pair, 3, delay)?;
    let started = Instant::now();
    while server.app.world().get::<OpenInventory>(entity).is_some() {
        ensure!(started.elapsed() < PATIENCE, "still open");
        std::thread::sleep(Duration::from_micros(500));
        server.tick();
    }
    server.app.world_mut().despawn(window);
    check(server, pair, delay).context("after a window")?;

    for effect in [StatusEffect::Invisibility, StatusEffect::Absorption] {
        server.app.world_mut().send_event(ApplyEffect {
            player: entity,
            effect,
            level: 1,
            ticks: 30,
        });
    }
    run(server, pair, 5, delay)?;
    let flags = server.app.world().get::<Flags>(entity).context("gone")?;
    ensure!(flags.invisible(), "the potion does nothing");
    check(server, pair, delay).context("invisible")?;
    run(server, pair, 40, delay)?;
    check(server, pair, delay).context("visible again")?;

    // Everything else that the game may put into a world, and take away.
    let world = server.app.world_mut();
    let layer = *world.get::<EntityLayerId>(entity).context("gone")?;
    let position = Position(world.get::<Position>(entity).context("gone")?.0 + DVec3::Y * 9.0);
    let mut extras = Vec::new();
    macro_rules! put {
        ($($bundle:ident)*) => {$(
            extras.push(world.spawn($bundle { layer, position, ..Default::default() }).id());
        )*};
    }
    put!(
        EggEntityBundle EnderDragonEntityBundle FireworkRocketEntityBundle IronGolemEntityBundle
        LightningEntityBundle SilverfishEntityBundle TntEntityBundle
    );
    run(server, pair, 3, delay)?;
    check(server, pair, delay).context("among creatures")?;
    for extra in extras {
        server.app.world_mut().entity_mut(extra).insert(Despawned);
    }
    run(server, pair, 3, delay)?;
    check(server, pair, delay).context("without creatures")
}

fn world_of(server: &mut Server, entity: Entity) -> Result<Mut<'_, Player>> {
    let world = server.app.world_mut();
    world.get_mut::<Player>(entity).context("gone")
}

/// Loses the connection and joins again, into the match.
fn come_back(server: &mut Server, pair: &mut [Peep; 2], who: usize, delay: usize) -> Result<()> {
    let (protocol, name) = (pair[who].protocol, pair[who].name.clone());
    pair[who].old = None;
    pair[who].new = None;
    let started = Instant::now();
    while server.player(&name).is_some() {
        ensure!(started.elapsed() < PATIENCE, "{name} stays in the game");
        server.tick();
        pair[1 - who].update()?;
        std::thread::sleep(Duration::from_micros(200));
    }
    pair[who] = Peep::join(server, protocol, &name)?;
    run(server, pair, 12, delay)?;
    let world = server.app.world();
    let player = world.get::<Player>(pair[who].entity).context("gone")?;
    ensure!(player.team.is_some(), "not back in the match");
    check(server, pair, delay).context("watching after coming back")?;
    run(server, pair, 120, delay)?;
    check(server, pair, delay).context("alive after coming back")
}

fn keep_places(server: &mut Server, ticks: i64) {
    let mut gameplay = server.app.world_mut().resource_mut::<Gameplay>();
    gameplay.rounds.rejoin_ticks = ticks;
}

/// Leaves for the lobby and goes back to the same match.
fn leave_and_rejoin(
    server: &mut Server,
    pair: &mut [Peep; 2],
    who: usize,
    delay: usize,
) -> Result<()> {
    pair[who].command("lobby")?;
    run(server, pair, 20, delay)?;
    let player = world_of(server, pair[who].entity)?;
    ensure!(player.match_id.is_none(), "still in the match");
    pair[who].command("rejoin")?;
    run(server, pair, 20, delay)?;
    let player = world_of(server, pair[who].entity)?;
    ensure!(player.team.is_some(), "not back in the match");
    check(server, pair, delay).context("watching after /rejoin")?;
    run(server, pair, 120, delay)?;
    check(server, pair, delay).context("alive after /rejoin")
}

fn play_match(server: &mut Server, pair: &mut [Peep; 2], delay: usize) -> Result<()> {
    for peep in pair.iter_mut() {
        peep.command("play bedwars_eight_one")?;
    }
    run(server, pair, 230, delay)?;
    check(server, pair, delay).context("at the start")?;
    walk(server, pair, delay).context("walking in the match")?;
    // 1.8 is in every pair, so it does not have to take its turn in each.
    let newer = usize::from(pair[0].protocol == OLD);
    let turn = pair[newer].protocol % 5 == 0;
    let actors = if turn {
        vec![newer, 1 - newer]
    } else {
        vec![newer]
    };
    for &who in &actors {
        use_everything(server, pair, who, delay).with_context(|| pair[who].name.clone())?;
    }
    for who in actors {
        come_back(server, pair, who, delay).context("reconnecting")?;
    }
    leave_and_rejoin(server, pair, newer, delay).context("leaving and rejoining")?;
    for victim in 0..2 {
        pair[victim].position[1] = 30.0;
        run(server, pair, 130, delay)?;
        check(server, pair, delay).context("after a death")?;
        walk(server, pair, delay).context("walking after a death")?;
    }
    // Without a kept place the match ends here.
    keep_places(server, 0);
    pair[0].command("lobby")?;
    run(server, pair, 40, delay)?;
    keep_places(server, Gameplay::default().rounds.rejoin_ticks);
    // One is back and the other still sees the results: neither lists the other.
    for index in 0..2 {
        let other = &pair[1 - index].name;
        let listed = pair[index]
            .tab
            .values()
            .any(|(name, listed, _)| *listed && name == other);
        ensure!(!listed, "{other} is still listed in another world");
    }
    run(server, pair, 100, delay)?;
    check(server, pair, delay).context("back in the lobby")?;
    walk(server, pair, delay).context("walking in the lobby again")?;
    if turn {
        play_again(server, pair, delay).context("the second match")?;
    }
    Ok(())
}

/// Another match, which ends when one player has lost their bed and dies.
fn play_again(server: &mut Server, pair: &mut [Peep; 2], delay: usize) -> Result<()> {
    for peep in pair.iter_mut() {
        peep.command("play bedwars_eight_one")?;
    }
    run(server, pair, 230, delay)?;
    check(server, pair, delay).context("at the start")?;
    let seat = world_of(server, pair[0].entity)?.seat().context("a seat")?;
    let mut game = server.app.world_mut().get_mut::<Match>(seat.id);
    game.as_mut().context("no match")?.teams[seat.team].bed = false;
    pair[0].position[1] = 30.0;
    run(server, pair, 20, delay)?;
    check(server, pair, delay).context("at the results")?;
    ensure!(
        world_of(server, pair[0].entity)?.alive().is_none(),
        "still alive"
    );
    for peep in pair.iter_mut() {
        peep.command("lobby")?;
    }
    run(server, pair, 40, delay)?;
    check(server, pair, delay).context("in the lobby")
}

fn meet(server: &mut Server, protocols: [i32; 2], delay: usize, fight: bool) -> Result<()> {
    let first = Peep::join(server, protocols[0], &format!("a{}", protocols[0]))?;
    let second = Peep::join(server, protocols[1], &format!("b{}", protocols[1]))?;
    let mut pair = [first, second];
    run(server, &mut pair, 5, 1)?;
    check(server, &mut pair, delay).context("in the lobby")?;
    walk(server, &mut pair, delay).context("walking in the lobby")?;
    if fight {
        play_match(server, &mut pair, delay)?;
    } else {
        // An admin takes another lobby while both are in this one.
        let lobby = server.app.world().resource::<Lobby>().clone();
        server.app.world_mut().send_event(NewLobby(lobby));
        run(server, &mut pair, 40, delay)?;
        check(server, &mut pair, delay).context("in a new lobby")?;
        walk(server, &mut pair, delay).context("walking in a new lobby")?;
    }
    let names = pair.each_ref().map(|peep| peep.name.clone());
    drop(pair);
    let started = Instant::now();
    while names.iter().any(|name| server.player(name).is_some()) {
        ensure!(started.elapsed() < PATIENCE, "players stay in the game");
        server.tick();
        std::thread::sleep(Duration::from_micros(200));
    }
    Ok(())
}

#[test]
fn players_of_different_releases_see_each_other() {
    let releases: Vec<_> = Table::all().iter().map(|table| table.protocol).collect();
    // Whoever is free takes the next release.
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        let mut failures = Vec::new();
        let mut server = Server::start().unwrap();
        loop {
            let turn = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(&protocol) = releases.get(turn) else {
                return failures;
            };
            // Three ticks stand for a client that is far away.
            let orders = [([OLD, protocol], 1), ([protocol, OLD], 3)];
            // A match is slow, so the two orders take turns.
            for (order, (pair, delay)) in orders.into_iter().enumerate() {
                let fight = protocol as usize % 2 == order;
                if let Err(error) = meet(&mut server, pair, delay, fight) {
                    failures.push(format!("{pair:?} delay {delay}: {error:#}"));
                    // The players left over would disturb the next pair.
                    server = Server::start().unwrap();
                }
            }
        }
    };
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let failures: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..threads.clamp(4, 12))
            .map(|_| scope.spawn(work))
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    assert!(
        failures.is_empty(),
        "{} pairs failed:\n{}",
        failures.len(),
        failures[..failures.len().min(3)].join("\n\n")
    );
}
