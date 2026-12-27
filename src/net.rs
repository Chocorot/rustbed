use crate::config::Settings;
use crate::server::Gate;
use std::borrow::Cow;
use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use valence::protocol::decode::PacketFrame;

use anyhow::{anyhow, bail, ensure, Context, Result};
use bytes::BytesMut;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;
use valence::client::{
    ClientBundle, ClientBundleArgs, ClientConnection, ReceivedPacket, SpawnClientsSet,
};
use valence::prelude::*;
use valence::protocol::packets::login::{LoginDisconnectS2c, LoginHelloC2s, LoginSuccessS2c};
use valence::protocol::packets::play::{
    ClickSlotC2s, CloseHandledScreenC2s, CloseScreenS2c, InventoryS2c, OpenScreenS2c,
    ScreenHandlerSlotUpdateS2c,
};
use valence::protocol::{
    Bounded, Decode, Encode, Packet, PacketDecoder, PacketEncoder, PacketSide, PacketState, VarInt,
};
use valence::{CompressionThreshold, PROTOCOL_VERSION};

mod again;
mod auth;
pub use auth::skin_of;
mod clicks;
mod legacy;
mod order;
mod pace;
pub use pace::Pace;
mod palette;
mod versions;

#[allow(unused_imports)] // The game opens its chests with it.
pub use clicks::chest_title;

const LEGACY_PROTOCOL: i32 = 47;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(12);
const PACKET_QUEUE: usize = 128;
const GOODBYE_TIMEOUT: Duration = Duration::from_secs(1);

/// How to talk to a client. The game itself speaks 1.20.1.
#[derive(Clone, Copy)]
enum Version {
    Legacy,
    Modern,
    Translated(&'static versions::Table),
}

impl Version {
    /// Development servers also accept releases that are still being tested.
    fn from_protocol(protocol: i32, development: bool) -> Option<Self> {
        match protocol {
            LEGACY_PROTOCOL => Some(Self::Legacy),
            PROTOCOL_VERSION => Some(Self::Modern),
            _ => versions::Table::find(protocol)
                .filter(|table| development || table.verified())
                .map(Self::Translated),
        }
    }
}

/// Whether every release has a sound, by its name in the newest ones.
pub fn plays_everywhere(sound: &str) -> bool {
    legacy::sounds::old_name(sound).is_some()
}

/// Whether every release has a particle, by its name in 1.20.1.
#[cfg(test)]
pub fn shows_everywhere(particle: &str) -> bool {
    let known = versions::tables::PARTICLES.iter();
    let index = known.clone().position(|name| *name == particle);
    index.is_some_and(|index| {
        let tables = versions::Table::all().iter();
        tables.clone().all(|table| table.particle(index).is_some())
    })
}

/// The supported releases, as shown to players, with neighbors joined into ranges.
pub fn releases() -> String {
    let mut known = vec![
        (LEGACY_PROTOCOL, "1.8", "1.8.9", true),
        (PROTOCOL_VERSION, "1.20", "1.20.1", true),
    ];
    known.extend(versions::Table::all().iter().map(|table| {
        let [first, .., last] = table.releases else {
            return (
                table.protocol,
                table.releases[0],
                table.releases[0],
                table.verified(),
            );
        };
        (table.protocol, *first, *last, table.verified())
    }));
    known.sort_unstable_by_key(|entry| entry.0);
    let ranges = known.split(|(.., supported)| !supported);
    let names: Vec<_> = ranges
        .filter_map(|range| {
            let (first, last) = (range.first()?.1, range.last()?.2);
            Some(if first == last {
                first.to_owned()
            } else {
                format!("{first}–{last}")
            })
        })
        .collect();
    names.join(", ")
}

/// Both sides of a client connection.
enum Session {
    Legacy(Box<legacy::Play>),
    Modern(Box<versions::windows::Windows>),
    Translated(Box<versions::Play>),
}

impl Session {
    fn new(version: Version, online: bool) -> Self {
        match version {
            Version::Legacy => Self::Legacy(Box::default()),
            Version::Modern => Self::Modern(Box::new(versions::windows::Windows::new(None))),
            Version::Translated(table) => {
                Self::Translated(Box::new(versions::Play::new(table, online)))
            }
        }
    }

    fn serverbound(
        &mut self,
        packet: PacketFrame,
        encoder: &mut PacketEncoder,
    ) -> Result<Vec<ReceivedPacket>> {
        match self {
            Self::Legacy(play) => play.serverbound(packet, encoder),
            Self::Modern(windows) => native(windows, packet, encoder),
            Self::Translated(play) => play.serverbound(packet, encoder),
        }
    }

    fn clientbound(&mut self, sent: order::Sent, encoder: &mut PacketEncoder) -> Result<()> {
        match self {
            Self::Legacy(play) => play.clientbound(sent.frame, encoder),
            Self::Translated(play) => play.clientbound(sent.frame, encoder),
            Self::Modern(windows) => relay(windows, sent, encoder),
        }
    }

    /// Sends what waits for its time, after the packets that just went by.
    fn flush(&mut self, encoder: &mut PacketEncoder) -> Result<()> {
        match self {
            Self::Legacy(play) => play.shared.entities.flush(encoder),
            Self::Translated(play) => play.shared.entities.flush(encoder),
            Self::Modern(_) => Ok(()),
        }
    }
}

/// Passes the game's packets on to a 1.20.1 client as they are, but for a slot
/// that would crash it.
fn relay(
    windows: &mut versions::windows::Windows,
    sent: order::Sent,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let order::Sent { raw, frame } = sent;
    let bad = frame.id == ScreenHandlerSlotUpdateS2c::ID && windows.lacks(&frame.decode()?);
    if !bad {
        encoder.append_bytes(&raw);
    }
    follow(windows, frame, encoder)
}

/// Keeps track of the windows a 1.20.1 client has.
fn follow(
    windows: &mut versions::windows::Windows,
    frame: PacketFrame,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    match frame.id {
        InventoryS2c::ID => windows.contents(frame.decode()?, encoder),
        ScreenHandlerSlotUpdateS2c::ID => windows.slot(frame.decode()?, encoder),
        OpenScreenS2c::ID => windows.open(frame.decode()?, encoder),
        CloseScreenS2c::ID => {
            windows.close(frame.decode::<CloseScreenS2c>()?.window_id);
            Ok(())
        }
        _ => Ok(()),
    }
}

/// A 1.20.1 client's packets reach the game as they are, apart from clicks in
/// windows with a container, which are predicted as for other releases.
fn native(
    windows: &mut versions::windows::Windows,
    frame: PacketFrame,
    encoder: &mut PacketEncoder,
) -> Result<Vec<ReceivedPacket>> {
    match frame.id {
        CloseHandledScreenC2s::ID => {
            let id = frame.decode::<CloseHandledScreenC2s>()?.window_id as u8;
            windows.left(id, encoder)?;
        }
        ClickSlotC2s::ID => {
            let click = frame.decode::<ClickSlotC2s>()?;
            if click.window_id != 0 {
                let click = windows.native_click(click, encoder)?;
                return click.iter().map(received).collect();
            }
            windows.follow(&click);
        }
        _ => {}
    }
    Ok(vec![to_received(frame)])
}

/// Accounts are only left unchecked where no other computer can connect.
pub fn auth_is_off(address: SocketAddr) -> bool {
    address.ip().is_loopback()
}

pub struct Network {
    address: SocketAddr,
    listener: Mutex<Option<std::net::TcpListener>>,
    auth: Option<auth::Online>,
    development: bool,
    gate: Gate,
}

impl Network {
    pub fn bind(address: SocketAddr, development: bool) -> Result<Self> {
        let listener = std::net::TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let auth = (!auth_is_off(address))
            .then(auth::Online::new)
            .transpose()?;
        Ok(Self {
            address,
            listener: Mutex::new(Some(listener)),
            auth,
            development,
            // Tests join under names that belong to someone.
            gate: Gate::new(
                &Settings {
                    skins: false,
                    ..Settings::default()
                },
                auth_is_off(address),
            ),
        })
    }

    /// Takes the server's gate, which holds the MOTD, the limit and the bans.
    pub fn with_gate(mut self, gate: Gate) -> Self {
        self.gate = gate;
        self
    }
}

#[derive(Resource)]
struct Clients {
    _runtime: Runtime,
    incoming: Mutex<mpsc::Receiver<(ClientBundleArgs, Pace)>>,
}

impl Plugin for Network {
    fn build(&self, app: &mut App) {
        let listener = self
            .listener
            .lock()
            .unwrap()
            .take()
            .expect("listener was already started");
        let runtime = Runtime::new().expect("create Minecraft network runtime");
        let (new_clients, incoming) = mpsc::channel(crate::game::MAX_PLAYERS);
        let server = Arc::new(Listener {
            new_clients,
            pending: Arc::new(Semaphore::new(crate::game::MAX_PLAYERS)),
            gate: self.gate.clone(),
            auth: self.auth.clone(),
            skins: auth::Skins::default(),
            compression: app.world().resource::<Server>().compression_threshold(),
            development: self.development,
        });
        let address = self.address;
        runtime.spawn(async move {
            if let Err(error) = serve(TcpListener::from_std(listener)?, server).await {
                tracing::error!(%address, %error, "Minecraft listener stopped");
            }
            Ok::<(), anyhow::Error>(())
        });
        app.insert_resource(Clients {
            _runtime: runtime,
            incoming: Mutex::new(incoming),
        })
        .add_systems(PreUpdate, spawn_clients.in_set(SpawnClientsSet));
    }
}

fn spawn_clients(world: &mut World) {
    let clients = world.resource::<Clients>();
    let mut pending = clients.incoming.lock().unwrap();
    let ready: Vec<_> = std::iter::from_fn(|| pending.try_recv().ok()).collect();
    drop(pending);
    for (args, pace) in ready {
        world.spawn((ClientBundle::new(args), pace));
    }
}

struct Listener {
    new_clients: mpsc::Sender<(ClientBundleArgs, Pace)>,
    pending: Arc<Semaphore>,
    gate: Gate,
    auth: Option<auth::Online>,
    skins: auth::Skins,
    compression: CompressionThreshold,
    development: bool,
}

async fn serve(listener: TcpListener, server: Arc<Listener>) -> Result<()> {
    loop {
        let (stream, peer) = listener.accept().await?;
        let Ok(pending) = server.pending.clone().try_acquire_owned() else {
            continue;
        };
        let server = server.clone();
        tokio::spawn(async move {
            if let Err(error) = connect(stream, peer, server, pending).await {
                tracing::debug!(%peer, %error, "Minecraft client disconnected");
            }
        });
    }
}

async fn connect(
    stream: TcpStream,
    peer: SocketAddr,
    server: Arc<Listener>,
    pending: OwnedSemaphorePermit,
) -> Result<()> {
    stream.set_nodelay(true)?;
    let (reader, writer) = stream.into_split();
    let mut reader = versions::secure::Reader::new(reader);
    let mut writer = versions::secure::Writer::new(writer);
    let mut decoder = PacketDecoder::new();
    let mut encoder = PacketEncoder::new();
    let session = timeout(HANDSHAKE_TIMEOUT, async {
        let frame = read_packet(&mut reader, &mut decoder).await?;
        ensure!(frame.id == 0, "expected handshake");
        let mut body = frame.body.as_ref();
        let protocol = VarInt::decode(&mut body)?.0;
        <Bounded<&str, 1024>>::decode(&mut body)?;
        u16::decode(&mut body)?;
        let next_state = VarInt::decode(&mut body)?.0;
        ensure!(matches!(next_state, 1 | 2), "unsupported handshake state");
        if next_state == 1 {
            status(
                &mut reader,
                &mut writer,
                &mut decoder,
                &mut encoder,
                protocol,
                &server,
            )
            .await?;
            return Ok(None);
        }
        let Some(version) = Version::from_protocol(protocol, server.development) else {
            disconnect(
                &mut writer,
                &mut encoder,
                &format!("Rustbed supports Minecraft Java {}.", releases()),
            )
            .await?;
            return Ok(None);
        };
        let frame = read_packet(&mut reader, &mut decoder).await?;
        ensure!(frame.id == 0, "expected login start");
        let start = match version {
            Version::Legacy => {
                let mut body = frame.body.as_ref();
                let name = <Bounded<&str, 16>>::decode(&mut body)?.0;
                ensure!(body.is_empty(), "unexpected legacy login data");
                versions::login::Start::named(name)
            }
            Version::Modern => {
                versions::login::Start::named(frame.decode::<LoginHelloC2s<'_>>()?.username.0)
            }
            Version::Translated(table) => versions::login::start(table, &frame.body)?,
        };
        let name = start.name;
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            disconnect(&mut writer, &mut encoder, "Invalid Minecraft username.").await?;
            return Ok(None);
        }
        if let Some(reason) = server.gate.refusal() {
            disconnect(&mut writer, &mut encoder, reason).await?;
            return Ok(None);
        }
        let profile = match (&server.auth, version) {
            (None, _) => {
                let mut profile = auth::Profile::offline(name);
                if server.gate.skins() {
                    profile.properties = server.skins.of(name).await;
                }
                profile
            }
            (Some(auth), Version::Translated(table)) => {
                versions::login::verify(
                    table,
                    auth,
                    &start,
                    &mut reader,
                    &mut writer,
                    &mut decoder,
                    &mut encoder,
                )
                .await?
            }
            (Some(auth), _) => {
                auth.verify(
                    name,
                    auth::Challenge::default(),
                    &mut reader,
                    &mut writer,
                    &mut decoder,
                    &mut encoder,
                )
                .await?
            }
        };
        let admission = match server.gate.admit(profile.id, &profile.name) {
            Ok(admission) => admission,
            Err(reason) => {
                disconnect(&mut writer, &mut encoder, &reason).await?;
                return Ok(None);
            }
        };

        let compresses = match version {
            Version::Translated(table) => versions::login::compresses(table),
            _ => true,
        };
        if compresses && server.compression.0 >= 0 {
            send(&mut writer, &mut encoder, 3, |out| {
                VarInt(server.compression.0).encode(out)
            })
            .await?;
            encoder.set_compression(server.compression);
            decoder.set_compression(server.compression);
        }
        let mut settings = None;
        if let Version::Translated(table) = version {
            settings = versions::login::finish(
                table,
                &server.gate.name(),
                &profile,
                &mut reader,
                &mut writer,
                &mut decoder,
                &mut encoder,
            )
            .await?
            .map(|body| versions::settings(table, &body))
            .transpose()?;
        } else if let Version::Legacy = version {
            send(&mut writer, &mut encoder, 2, |mut out| {
                profile.id.to_string().encode(&mut out)?;
                name.encode(out)
            })
            .await?;
        } else {
            encoder.append_packet(&LoginSuccessS2c {
                uuid: profile.id,
                username: Bounded(name),
                properties: Cow::Owned(
                    profile
                        .properties
                        .iter()
                        .map(|property| valence::protocol::profile::Property {
                            name: property.name.as_str(),
                            value: property.value.as_str(),
                            signature: property.signature.as_deref(),
                        })
                        .collect(),
                ),
            })?;
            writer.write_all(&encoder.take()).await?;
        }
        Ok::<_, anyhow::Error>(Some((version, profile, settings, admission)))
    })
    .await
    .context("login timed out")??;

    drop(pending);
    let Some((version, profile, settings, _admission)) = session else {
        return Ok(());
    };
    let (to_game, from_socket) = mpsc::channel(PACKET_QUEUE);
    let (to_socket, mut from_game) = mpsc::channel(16);
    let pace = Pace::default();
    let mut game_encoder = PacketEncoder::new();
    game_encoder.set_compression(server.compression);
    server
        .new_clients
        .send((
            ClientBundleArgs {
                username: profile.name,
                uuid: profile.id,
                ip: peer.ip(),
                properties: profile.properties,
                conn: Box::new(Connection {
                    incoming: from_socket,
                    waiting: pace::Waiting::new(pace.clone()),
                    outgoing: to_socket,
                }),
                enc: game_encoder,
            },
            pace,
        ))
        .await
        .map_err(|_| anyhow!("game stopped"))?;

    if let Some(settings) = settings {
        to_game
            .try_send(settings)
            .map_err(|_| anyhow!("game stopped"))?;
    }
    let mut session = Session::new(version, server.auth.is_some());
    let mut internal = PacketDecoder::new();
    internal.set_compression(server.compression);
    let mut order = order::Order::default();
    let mut again = again::Again::new(version);
    loop {
        tokio::select! {
            received = read_packet(&mut reader, &mut decoder) => {
                let received = received?;
                let ready = again.heard(&received);
                for packet in session.serverbound(received, &mut encoder)? {
                    // A closed queue means that the game let this player go.
                    // Its last packets, such as the reason, must still go out.
                    if let Err(TrySendError::Full(_)) = to_game.try_send(packet) {
                        bail!("incoming packet queue is full");
                    }
                }
                for sent in ready {
                    session.clientbound(sent, &mut encoder)?;
                }
                session.flush(&mut encoder)?;
                let reply = encoder.take();
                timeout(HANDSHAKE_TIMEOUT, writer.write_all(&reply)).await??;
            }
            batch = from_game.recv() => {
                let Some(batch) = batch else { break };
                let batch = order.arrange(batch, &mut internal)?;
                for sent in again.hold(batch, Instant::now(), &mut encoder)? {
                    session.clientbound(sent, &mut encoder)?;
                }
                session.flush(&mut encoder)?;
                let bytes = encoder.take();
                timeout(HANDSHAKE_TIMEOUT, writer.write_all(&bytes)).await??;
            }
            else => break,
        }
        if from_game.is_closed() && from_game.is_empty() {
            break;
        }
    }
    // Closing with packets unread would reset the connection, and the client
    // would lose the reason. Say goodbye and read until the client does.
    writer.shutdown().await?;
    let mut rest = [0; 1024];
    let _ = timeout(GOODBYE_TIMEOUT, async {
        while reader.read(&mut rest).await? != 0 {}
        Ok::<_, std::io::Error>(())
    })
    .await;
    Ok(())
}

struct Connection {
    incoming: mpsc::Receiver<ReceivedPacket>,
    waiting: pace::Waiting,
    outgoing: mpsc::Sender<BytesMut>,
}

impl ClientConnection for Connection {
    fn try_send(&mut self, bytes: BytesMut) -> Result<()> {
        self.outgoing
            .try_send(bytes)
            .map_err(|_| anyhow!("outgoing packet queue is full or closed"))
    }

    fn try_recv(&mut self) -> Result<Option<ReceivedPacket>> {
        let incoming = &mut self.incoming;
        self.waiting
            .take(Instant::now(), || match incoming.try_recv() {
                Ok(packet) => Ok(Some(packet)),
                Err(mpsc::error::TryRecvError::Empty) => Ok(None),
                Err(mpsc::error::TryRecvError::Disconnected) => bail!("socket closed"),
            })
    }

    fn len(&self) -> usize {
        self.incoming.len() + self.waiting.len()
    }
}

fn to_received(packet: PacketFrame) -> ReceivedPacket {
    ReceivedPacket {
        timestamp: Instant::now(),
        id: packet.id,
        body: packet.body.freeze(),
    }
}

fn received<P: Packet + Encode>(packet: &P) -> Result<ReceivedPacket> {
    let mut bytes = Vec::new();
    packet.encode(&mut bytes)?;
    Ok(ReceivedPacket {
        timestamp: std::time::Instant::now(),
        id: P::ID,
        body: bytes::Bytes::from(bytes),
    })
}

async fn read_packet(
    reader: &mut (impl AsyncRead + Unpin),
    decoder: &mut PacketDecoder,
) -> Result<PacketFrame> {
    loop {
        if let Some(packet) = decoder.try_next_packet()? {
            return Ok(packet);
        }
        let mut buf = decoder.take_capacity();
        buf.reserve(8192);
        ensure!(reader.read_buf(&mut buf).await? != 0, "socket closed");
        decoder.queue_bytes(buf);
    }
}

async fn status(
    reader: &mut (impl AsyncRead + Unpin),
    writer: &mut (impl AsyncWrite + Unpin),
    decoder: &mut PacketDecoder,
    encoder: &mut PacketEncoder,
    protocol: i32,
    server: &Listener,
) -> Result<()> {
    let request = read_packet(reader, decoder).await?;
    ensure!(
        request.id == 0 && request.body.is_empty(),
        "expected status request"
    );
    let protocol = if Version::from_protocol(protocol, server.development).is_some() {
        protocol
    } else {
        versions::Table::newest().protocol
    };
    let response = json!({
        "version": { "name": format!("Rustbed {}", releases()), "protocol": protocol },
        "players": { "max": server.gate.max_players(), "online": server.gate.online(), "sample": [] },
        "description": { "text": server.gate.motd() }
    })
    .to_string();
    send(writer, encoder, 0, |out| response.encode(out)).await?;
    let ping = read_packet(reader, decoder).await?;
    ensure!(ping.id == 1 && ping.body.len() == 8, "expected ping");
    send(writer, encoder, 1, |out| {
        out.extend_from_slice(&ping.body);
        Ok(())
    })
    .await
}

async fn disconnect(
    writer: &mut (impl AsyncWrite + Unpin),
    encoder: &mut PacketEncoder,
    reason: &str,
) -> Result<()> {
    encoder.append_packet(&LoginDisconnectS2c {
        reason: Cow::Owned(reason.to_owned().into_text()),
    })?;
    Ok(writer.write_all(&encoder.take()).await?)
}

#[derive(Debug)]
struct RawPacket<'a> {
    id: i32,
    body: &'a [u8],
}

impl Packet for RawPacket<'_> {
    const ID: i32 = 0;
    const NAME: &'static str = "native packet";
    const SIDE: PacketSide = PacketSide::Clientbound;
    const STATE: PacketState = PacketState::Play;

    fn encode_with_id(&self, mut out: impl Write) -> Result<()> {
        VarInt(self.id).encode(&mut out)?;
        self.encode(out)
    }
}

impl Encode for RawPacket<'_> {
    fn encode(&self, mut out: impl Write) -> Result<()> {
        Ok(out.write_all(self.body)?)
    }
}

fn write(
    encoder: &mut PacketEncoder,
    id: i32,
    body: impl FnOnce(&mut Vec<u8>) -> Result<()>,
) -> Result<()> {
    let mut packet = Vec::new();
    body(&mut packet)?;
    encoder.append_packet(&RawPacket { id, body: &packet })
}

async fn send(
    writer: &mut (impl AsyncWrite + Unpin),
    encoder: &mut PacketEncoder,
    id: i32,
    body: impl FnOnce(&mut Vec<u8>) -> Result<()>,
) -> Result<()> {
    write(encoder, id, body)?;
    Ok(writer.write_all(&encoder.take()).await?)
}
