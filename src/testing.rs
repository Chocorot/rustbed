//! Clients for tests that talk to the game without a network.
//!
//! From the `testing` module of Valence, which only builds together with Valence's
//! own network and the old encryption library of that. Copyright (c) 2022 Ryan
//! Johnson, under the MIT License:
//! <https://github.com/valence-rs/valence/blob/main/LICENSE.txt>

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, Once};
use std::time::Instant;

use bytes::{Buf, BufMut, BytesMut};
use valence::client::{ClientBundle, ClientBundleArgs, ClientConnection, ReceivedPacket};
use valence::log::LogPlugin;
use valence::prelude::*;
use valence::protocol::decode::PacketFrame;
use valence::protocol::{Decode, Encode, Packet, PacketDecoder, PacketEncoder, VarInt};

/// Adds Valence's plugins. Only the first test of a run gets the log, which can
/// be started just once.
pub fn add_plugins(app: &mut App) {
    static ONCE: Once = Once::new();
    let mut plugins = DefaultPlugins.build().disable::<LogPlugin>();
    ONCE.call_once(|| plugins = DefaultPlugins.build());
    app.add_plugins(plugins);
}

/// A client to spawn, and what plays its other end.
pub fn create_mock_client(name: impl Into<String>) -> (ClientBundle, MockClientHelper) {
    let connection = MockConnection::default();
    let bundle = ClientBundle::new(ClientBundleArgs {
        username: name.into(),
        uuid: Uuid::from_bytes(rand::random()),
        ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
        properties: Default::default(),
        conn: Box::new(connection.clone()),
        enc: PacketEncoder::new(),
    });
    let helper = MockClientHelper {
        connection,
        decoder: PacketDecoder::new(),
        scratch: BytesMut::new(),
    };
    (bundle, helper)
}

/// Clones share their buffers.
#[derive(Clone, Default)]
struct MockConnection(Arc<Mutex<Buffers>>);

#[derive(Default)]
struct Buffers {
    to_server: VecDeque<ReceivedPacket>,
    to_client: BytesMut,
}

impl ClientConnection for MockConnection {
    fn try_send(&mut self, bytes: BytesMut) -> anyhow::Result<()> {
        self.0.lock().unwrap().to_client.unsplit(bytes);
        Ok(())
    }

    fn try_recv(&mut self) -> anyhow::Result<Option<ReceivedPacket>> {
        Ok(self.0.lock().unwrap().to_server.pop_front())
    }

    fn len(&self) -> usize {
        self.0.lock().unwrap().to_server.len()
    }
}

/// Sends packets as the client, and reads those that it got.
pub struct MockClientHelper {
    connection: MockConnection,
    decoder: PacketDecoder,
    scratch: BytesMut,
}

impl MockClientHelper {
    #[track_caller]
    pub fn send<P: Packet + Encode>(&mut self, packet: &P) {
        packet
            .encode_with_id((&mut self.scratch).writer())
            .expect("failed to encode packet");
        let mut bytes = self.scratch.split();
        let id = VarInt::decode_partial((&mut bytes).reader()).expect("failed to decode packet ID");
        let packet = ReceivedPacket {
            timestamp: Instant::now(),
            id,
            body: bytes.freeze(),
        };
        let mut buffers = self.connection.0.lock().unwrap();
        buffers.to_server.push_back(packet);
    }

    /// All that came since the last time.
    #[track_caller]
    pub fn collect_received(&mut self) -> PacketFrames {
        let bytes = self.connection.0.lock().unwrap().to_client.split();
        self.decoder.queue_bytes(bytes);
        let mut frames = Vec::new();
        while let Some(frame) = self
            .decoder
            .try_next_packet()
            .expect("failed to decode packet frame")
        {
            frames.push(frame);
        }
        PacketFrames(frames)
    }

    pub fn clear_received(&mut self) {
        self.connection.0.lock().unwrap().to_client.clear();
    }
}

#[derive(Clone, Debug)]
pub struct PacketFrames(pub Vec<PacketFrame>);

impl PacketFrames {
    #[track_caller]
    pub fn assert_count<P: Packet>(&self, expected: usize) {
        let count = self.0.iter().filter(|frame| frame.id == P::ID).count();
        assert_eq!(expected, count, "unexpected packet count for {}", P::NAME);
    }

    /// The first packet of this type. Panics if there is none.
    #[track_caller]
    pub fn first<'a, P: Packet + Decode<'a>>(&'a self) -> P {
        match self.0.iter().find(|frame| frame.id == P::ID) {
            Some(frame) => frame.decode::<P>().unwrap(),
            None => panic!("failed to find packet {}", P::NAME),
        }
    }
}
