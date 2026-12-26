use anyhow::{ensure, Result};
use tokio::io::{AsyncRead, AsyncWrite};
use valence::prelude::*;
use valence::protocol::{Bounded, Decode, Encode, PacketDecoder, PacketEncoder};

use super::super::auth::{Challenge, Online, PlayerKey, Profile};
use super::super::{read_packet, send};
use super::secure::{self, Reader, Writer};
use super::{config, table::*};

const ACKNOWLEDGED: i32 = 3;

pub(in crate::net) struct Start<'a> {
    pub name: &'a str,
    key: Option<PlayerKey>,
}

impl<'a> Start<'a> {
    pub fn named(name: &'a str) -> Self {
        Self { name, key: None }
    }
}

/// Reads the first login packet.
pub(in crate::net) fn start<'a>(table: &Table, mut body: &'a [u8]) -> Result<Start<'a>> {
    let name = <Bounded<&str, 16>>::decode(&mut body)?.0;
    let mut key = None;
    // Accounts only signed their logins in 1.19 to 1.19.2.
    if (V1_19..V1_19_3).contains(&table.protocol) && bool::decode(&mut body)? {
        i64::decode(&mut body)?; // Expiry.
        key = Some(PlayerKey::new(<&[u8]>::decode(&mut body)?)?);
        <&[u8]>::decode(&mut body)?; // Mojang's signature, for signed chat.
    }
    if table.protocol >= V1_20_2 {
        Uuid::decode(&mut body)?;
    } else if table.protocol >= V1_19_1 {
        Option::<Uuid>::decode(&mut body)?;
    }
    ensure!(body.is_empty(), "unexpected login data");
    Ok(Start { name, key })
}

pub(in crate::net) async fn verify(
    table: &Table,
    online: &Online,
    start: &Start<'_>,
    reader: &mut Reader<impl AsyncRead + Unpin>,
    writer: &mut Writer<impl AsyncWrite + Unpin>,
    decoder: &mut PacketDecoder,
    encoder: &mut PacketEncoder,
) -> Result<Profile> {
    if table.protocol >= V26_4 {
        return secure::login(table, online, start.name, reader, writer, decoder, encoder).await;
    }
    let challenge = Challenge {
        asks_to_authenticate: table.protocol >= V1_20_5,
        may_be_signed: (V1_19..V1_19_3).contains(&table.protocol),
        key: start.key.as_ref(),
    };
    online
        .verify(start.name, challenge, reader, writer, decoder, encoder)
        .await
}

/// 26.4 moved compression into the connection options, where Rustbed leaves
/// it off.
pub(in crate::net) fn compresses(table: &Table) -> bool {
    table.protocol < V26_4
}

/// Accepts the player and, from 1.20.2, goes through the configuration phase.
/// Returns the client settings if they arrived there. `server` is the name
/// that F3 shows.
pub(in crate::net) async fn finish(
    table: &Table,
    server: &str,
    profile: &Profile,
    reader: &mut (impl AsyncRead + Unpin),
    writer: &mut (impl AsyncWrite + Unpin),
    decoder: &mut PacketDecoder,
    encoder: &mut PacketEncoder,
) -> Result<Option<Vec<u8>>> {
    send(writer, encoder, 2, |out| {
        if table.protocol < V1_16 {
            profile.id.to_string().encode(&mut *out)?;
        } else {
            profile.id.encode(&mut *out)?;
        }
        profile.name.encode(&mut *out)?;
        if table.protocol >= V1_19 {
            profile.properties.encode(&mut *out)?;
        }
        if (V1_20_5..V1_21_2).contains(&table.protocol) {
            true.encode(&mut *out)?; // Disconnect on malformed packets, as usual.
        }
        if table.protocol >= V26_2 {
            Uuid::from_u128(rand::random()).encode(&mut *out)?; // Session.
        }
        if table.protocol >= V26_4 {
            0u8.encode(out)?; // No connection options.
        }
        Ok(())
    })
    .await?;
    if table.protocol < V1_20_2 {
        return Ok(None);
    }
    let packet = read_packet(reader, decoder).await?;
    ensure!(
        packet.id == ACKNOWLEDGED && packet.body.is_empty(),
        "expected login acknowledgement"
    );
    config::configure(table, server, reader, writer, decoder, encoder).await
}
