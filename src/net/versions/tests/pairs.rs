//! Two clients of different releases in one match. Each keeps what a real
//! client would know about the other, and has to agree with the game.

use valence::entity::EntityId;

use crate::game::matches::Match;
use crate::game::player::Player;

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

    fn see(&mut self, line: &str) -> Result<()> {
        let rest = line.split_once(' ').map_or("", |(_, rest)| rest);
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
                        body.var()?;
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
                    1 | 2 => {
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
                body.var()?;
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
        for (about, data, line) in arrived {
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
        let player = world.get::<Player>(other.entity).context("gone")?;
        let color = player.match_id.and_then(|id| {
            let game = world.get::<Match>(id)?;
            Some(game.base(player.team?).color.name())
        });
        let team = viewer
            .teams
            .iter()
            .find(|(_, members)| members.contains(&other.name))
            .map(|(team, _)| team.as_str());
        let right = match (team, color) {
            (Some(team), Some(color)) => team.ends_with(color),
            (team, color) => team.is_none() && color.is_none(),
        };
        ensure!(
            right,
            problem(format!("in team {team:?}, not of color {color:?}"))
        );
        let Some(body) = viewer.bodies.get(&id) else {
            return Err(problem("no body".into()));
        };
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

fn play_match(server: &mut Server, pair: &mut [Peep; 2], delay: usize) -> Result<()> {
    for peep in pair.iter_mut() {
        peep.command("play bedwars_eight_one")?;
    }
    run(server, pair, 230, delay)?;
    check(server, pair, delay).context("at the start")?;
    walk(server, pair, delay).context("walking in the match")?;
    for victim in 0..2 {
        pair[victim].position[1] = 30.0;
        run(server, pair, 130, delay)?;
        check(server, pair, delay).context("after a death")?;
        walk(server, pair, delay).context("walking after a death")?;
    }
    pair[0].command("lobby")?;
    run(server, pair, 40, delay)?;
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
    walk(server, pair, delay).context("walking in the lobby again")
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
    let failures: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = releases
            .chunks(releases.len().div_ceil(6))
            .map(|part| {
                scope.spawn(move || {
                    let mut failures = Vec::new();
                    let mut server = Server::start().unwrap();
                    for &protocol in part {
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
                    failures
                })
            })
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
