use std::borrow::Cow;
use std::collections::HashSet;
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
use tokio::sync::{mpsc, OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;
use valence::client::{
    ClientBundle, ClientBundleArgs, ClientConnection, ReceivedPacket, SpawnClientsSet,
};
use valence::prelude::*;
use valence::protocol::packets::login::{LoginDisconnectS2c, LoginHelloC2s, LoginSuccessS2c};
use valence::protocol::{
    Bounded, Decode, Encode, Packet, PacketDecoder, PacketEncoder, PacketSide, PacketState, VarInt,
};
use valence::{CompressionThreshold, PROTOCOL_VERSION};

mod auth;
mod latest;
mod legacy;
mod palette;

const LEGACY_PROTOCOL: i32 = 47;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(12);
const PACKET_QUEUE: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Version {
    Legacy,
    Modern,
    Latest,
}

impl Version {
    fn from_protocol(protocol: i32) -> Option<Self> {
        match protocol {
            LEGACY_PROTOCOL => Some(Self::Legacy),
            PROTOCOL_VERSION => Some(Self::Modern),
            latest::PROTOCOL => Some(Self::Latest),
            _ => None,
        }
    }
}

pub struct Network {
    address: SocketAddr,
    listener: Mutex<Option<std::net::TcpListener>>,
    auth: Option<auth::Online>,
}

impl Network {
    pub fn bind(address: SocketAddr) -> Result<Self> {
        let listener = std::net::TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let auth = (!address.ip().is_loopback())
            .then(auth::Online::new)
            .transpose()?;
        Ok(Self {
            address,
            listener: Mutex::new(Some(listener)),
            auth,
        })
    }
}

#[derive(Resource)]
struct Clients {
    _runtime: Runtime,
    incoming: Mutex<mpsc::Receiver<ClientBundleArgs>>,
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
            players: Arc::new(Semaphore::new(crate::game::MAX_PLAYERS)),
            active: Mutex::new(HashSet::new()),
            auth: self.auth.clone(),
            compression: app.world().resource::<Server>().compression_threshold(),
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
    for args in ready {
        world.spawn(ClientBundle::new(args));
    }
}

struct Listener {
    new_clients: mpsc::Sender<ClientBundleArgs>,
    pending: Arc<Semaphore>,
    players: Arc<Semaphore>,
    active: Mutex<HashSet<Uuid>>,
    auth: Option<auth::Online>,
    compression: CompressionThreshold,
}

struct ActivePlayer {
    server: Arc<Listener>,
    uuid: Uuid,
    _permit: OwnedSemaphorePermit,
}

impl Drop for ActivePlayer {
    fn drop(&mut self) {
        self.server.active.lock().unwrap().remove(&self.uuid);
    }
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
    let mut reader = latest::secure::Reader::new(reader);
    let mut writer = latest::secure::Writer::new(writer);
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
        let Some(version) = Version::from_protocol(protocol) else {
            disconnect(
                &mut writer,
                &mut encoder,
                "Supported Java versions: 1.8.x, 1.20–1.20.1, and 26.4.1.",
            )
            .await?;
            return Ok(None);
        };
        let frame = read_packet(&mut reader, &mut decoder).await?;
        let name = if version == Version::Legacy {
            ensure!(frame.id == 0, "expected login start");
            let mut body = frame.body.as_ref();
            let name = <Bounded<&str, 16>>::decode(&mut body)?.0;
            ensure!(body.is_empty(), "unexpected legacy login data");
            name
        } else if version == Version::Latest {
            ensure!(frame.id == 0, "expected login start");
            let mut body = frame.body.as_ref();
            let name = <Bounded<&str, 16>>::decode(&mut body)?.0;
            Uuid::decode(&mut body)?;
            ensure!(body.is_empty(), "unexpected login data");
            name
        } else {
            frame.decode::<LoginHelloC2s<'_>>()?.username.0
        };
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            disconnect(&mut writer, &mut encoder, "Invalid Minecraft username.").await?;
            return Ok(None);
        }
        let Ok(permit) = server.players.clone().try_acquire_owned() else {
            disconnect(&mut writer, &mut encoder, "Skyforge is full.").await?;
            return Ok(None);
        };
        let profile = match &server.auth {
            Some(auth) if version == Version::Latest => {
                latest::secure::login(
                    auth,
                    name,
                    &mut reader,
                    &mut writer,
                    &mut decoder,
                    &mut encoder,
                )
                .await?
            }
            Some(auth) => {
                auth.verify(name, &mut reader, &mut writer, &mut decoder, &mut encoder)
                    .await?
            }
            None => auth::Profile::offline(name),
        };
        let fresh = server.active.lock().unwrap().insert(profile.id);
        if !fresh {
            disconnect(
                &mut writer,
                &mut encoder,
                "This account is already connected.",
            )
            .await?;
            return Ok(None);
        }
        let active = ActivePlayer {
            server: server.clone(),
            uuid: profile.id,
            _permit: permit,
        };

        if version != Version::Latest && server.compression.0 >= 0 {
            send(&mut writer, &mut encoder, 3, |out| {
                VarInt(server.compression.0).encode(out)
            })
            .await?;
            encoder.set_compression(server.compression);
            decoder.set_compression(server.compression);
        }
        if version == Version::Latest {
            latest::config::finish_login(
                &profile,
                &mut reader,
                &mut writer,
                &mut decoder,
                &mut encoder,
            )
            .await?;
            latest::config::configure(&mut reader, &mut writer, &mut decoder, &mut encoder).await?;
        } else if version == Version::Legacy {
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
        Ok::<_, anyhow::Error>(Some((version, profile, active)))
    })
    .await
    .context("login timed out")??;

    drop(pending);
    let Some((version, profile, _active)) = session else {
        return Ok(());
    };
    let (to_game, from_socket) = mpsc::channel(PACKET_QUEUE);
    let (to_socket, mut from_game) = mpsc::channel(16);
    let mut game_encoder = PacketEncoder::new();
    game_encoder.set_compression(server.compression);
    server
        .new_clients
        .send(ClientBundleArgs {
            username: profile.name,
            uuid: profile.id,
            ip: peer.ip(),
            properties: profile.properties,
            conn: Box::new(Connection {
                incoming: from_socket,
                outgoing: to_socket,
            }),
            enc: game_encoder,
        })
        .await
        .map_err(|_| anyhow!("game stopped"))?;

    let mut legacy = legacy::Play::default();
    let mut latest = latest::Play::new(server.auth.is_some());
    let mut internal = PacketDecoder::new();
    internal.set_compression(server.compression);
    loop {
        tokio::select! {
            received = read_packet(&mut reader, &mut decoder) => {
                let packet = received?;
                let packets = match version {
                    Version::Legacy => legacy.serverbound(packet, &mut encoder)?,
                    Version::Latest => latest.serverbound(packet, &mut encoder)?,
                    Version::Modern => vec![to_received(packet)],
                };
                for packet in packets {
                    to_game.try_send(packet).map_err(|_| anyhow!("incoming packet queue is full or closed"))?;
                }
                let reply = encoder.take();
                timeout(HANDSHAKE_TIMEOUT, writer.write_all(&reply)).await??;
            }
            batch = from_game.recv() => {
                let Some(batch) = batch else { break };
                let bytes = if version != Version::Modern {
                    internal.queue_bytes(batch);
                    while let Some(packet) = internal.try_next_packet()? {
                        match version {
                            Version::Legacy => legacy.clientbound(packet, &mut encoder)?,
                            Version::Latest => latest.clientbound(packet, &mut encoder)?,
                            Version::Modern => unreachable!(),
                        }
                    }
                    encoder.take()
                } else {
                    encoder.append_bytes(&batch);
                    encoder.take()
                };
                timeout(HANDSHAKE_TIMEOUT, writer.write_all(&bytes)).await??;
            }
            else => break,
        }
        if from_game.is_closed() && from_game.is_empty() {
            break;
        }
    }
    Ok(())
}

struct Connection {
    incoming: mpsc::Receiver<ReceivedPacket>,
    outgoing: mpsc::Sender<BytesMut>,
}

impl ClientConnection for Connection {
    fn try_send(&mut self, bytes: BytesMut) -> Result<()> {
        self.outgoing
            .try_send(bytes)
            .map_err(|_| anyhow!("outgoing packet queue is full or closed"))
    }

    fn try_recv(&mut self) -> Result<Option<ReceivedPacket>> {
        match self.incoming.try_recv() {
            Ok(packet) => Ok(Some(packet)),
            Err(mpsc::error::TryRecvError::Empty) => Ok(None),
            Err(mpsc::error::TryRecvError::Disconnected) => bail!("socket closed"),
        }
    }

    fn len(&self) -> usize {
        self.incoming.len()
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
    let protocol = if Version::from_protocol(protocol).is_some() {
        protocol
    } else {
        latest::PROTOCOL
    };
    let online = server.active.lock().unwrap().len();
    let response = json!({
        "version": { "name": "Skyforge 1.8.x / 1.20.1 / 26.4.1", "protocol": protocol },
        "players": { "max": crate::game::MAX_PLAYERS, "online": online, "sample": [] },
        "description": { "text": "Skyforge | Island Bed Wars" }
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
