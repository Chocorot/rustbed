use std::sync::OnceLock;

use anyhow::{anyhow, ensure, Result};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use valence::nbt::{self, Compound, List, Value};
use valence::protocol::{Decode, Encode, PacketDecoder, PacketEncoder, VarInt};

use super::super::{auth::Profile, read_packet, send, write};
use super::ids::{config_in, config_out, login_in, login_out};

const REGISTRIES: &[u8] = include_bytes!("data/registries.nbt");
const TAGS: &[u8] = include_bytes!("data/tags.nbt");

type ConfigPackets = Vec<(i32, Vec<u8>)>;
static CONFIG: OnceLock<Result<ConfigPackets>> = OnceLock::new();

pub(in crate::net) async fn finish_login(
    profile: &Profile,
    reader: &mut (impl AsyncRead + Unpin),
    writer: &mut (impl AsyncWrite + Unpin),
    decoder: &mut PacketDecoder,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    send(writer, encoder, login_out::LOGIN_FINISHED, |out| {
        profile.id.encode(&mut *out)?;
        profile.name.encode(&mut *out)?;
        profile.properties.encode(&mut *out)?;
        valence::prelude::Uuid::from_u128(rand::random()).encode(&mut *out)?;
        0u8.encode(out)
    })
    .await?;
    let ack = read_packet(reader, decoder).await?;
    ensure!(
        ack.id == login_in::LOGIN_ACKNOWLEDGED && ack.body.is_empty(),
        "expected login acknowledgement"
    );
    Ok(())
}

pub(in crate::net) async fn configure(
    reader: &mut (impl AsyncRead + Unpin),
    writer: &mut (impl AsyncWrite + Unpin),
    decoder: &mut PacketDecoder,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    send(writer, encoder, config_out::SELECT_KNOWN_PACKS, |out| {
        VarInt(1).encode(&mut *out)?;
        "minecraft".encode(&mut *out)?;
        "core".encode(&mut *out)?;
        super::RELEASE.encode(out)
    })
    .await?;

    let uses_vanilla_pack = loop {
        let packet = read_packet(reader, decoder).await?;
        if packet.id == config_in::SELECT_KNOWN_PACKS {
            let mut body = packet.body.as_ref();
            let count = VarInt::decode(&mut body)?.0;
            ensure!(
                (0..=1).contains(&count),
                "unexpected configuration pack selection"
            );
            break if count == 0 {
                false
            } else {
                let namespace = <&str>::decode(&mut body)?;
                let name = <&str>::decode(&mut body)?;
                let version = <&str>::decode(&mut body)?;
                namespace == "minecraft" && name == "core" && version == super::RELEASE
            };
        }
        ensure!(
            packet.id != config_in::FINISH_CONFIGURATION,
            "configuration finished before registry data"
        );
    };

    let config = CONFIG
        .get_or_init(build_config)
        .as_ref()
        .map_err(|error| anyhow!("{error:#}"))?;
    for (id, data) in config {
        if *id == config_out::REGISTRY_DATA && uses_vanilla_pack {
            // The companion entry contains the same registry IDs and names
            // with the elements supplied by the client's vanilla core pack.
            continue;
        }
        if *id == KNOWN_REGISTRY && !uses_vanilla_pack {
            continue;
        }
        let id = if *id == KNOWN_REGISTRY {
            config_out::REGISTRY_DATA
        } else {
            *id
        };
        write(encoder, id, |out| {
            out.extend_from_slice(data);
            Ok(())
        })?;
    }
    writer.write_all(&encoder.take()).await?;
    loop {
        let packet = read_packet(reader, decoder).await?;
        if packet.id == config_in::FINISH_CONFIGURATION {
            ensure!(
                packet.body.is_empty(),
                "invalid configuration acknowledgement"
            );
            return Ok(());
        }
    }
}

const KNOWN_REGISTRY: i32 = -1;

fn build_config() -> Result<ConfigPackets> {
    fn compound(data: &[u8]) -> Result<Compound> {
        let mut named = Vec::with_capacity(data.len() + 2);
        named.extend_from_slice(&[10, 0, 0]);
        named.extend_from_slice(&data[1..]);
        Ok(nbt::from_binary(&mut named.as_slice())?.0)
    }
    let mut packets = Vec::new();
    let mut features = Vec::new();
    VarInt(1).encode(&mut features)?;
    "minecraft:vanilla".encode(&mut features)?;
    packets.push((config_out::UPDATE_ENABLED_FEATURES, features));

    for (name, registry) in compound(REGISTRIES)?.iter() {
        let Value::Compound(registry) = registry else {
            anyhow::bail!("invalid registry {name}")
        };
        let Some(Value::List(List::Compound(entries))) = registry.get("value") else {
            // A zero-entry registry is represented as an end list.
            let mut empty = Vec::new();
            name.encode(&mut empty)?;
            VarInt(0).encode(&mut empty)?;
            packets.push((config_out::REGISTRY_DATA, empty.clone()));
            packets.push((KNOWN_REGISTRY, empty));
            continue;
        };
        let mut entries = entries
            .iter()
            .map(|entry| {
                let id = integer(entry, "id")?;
                let key = string(entry, "name")?;
                let element = match entry.get("element") {
                    Some(Value::Compound(value)) => Some(value),
                    _ => None,
                };
                Ok((id, key, element))
            })
            .collect::<Result<Vec<_>>>()?;
        entries.sort_unstable_by_key(|entry| entry.0);
        let mut full = Vec::new();
        name.encode(&mut full)?;
        VarInt(entries.len() as i32).encode(&mut full)?;
        let mut known = full.clone();
        for (index, (id, name, element)) in entries.into_iter().enumerate() {
            ensure!(id == index as i32, "non-contiguous registry IDs");
            name.encode(&mut full)?;
            element.is_some().encode(&mut full)?;
            if let Some(element) = element {
                encode_nbt(element, &mut full)?;
            }
            name.encode(&mut known)?;
            false.encode(&mut known)?;
        }
        packets.push((config_out::REGISTRY_DATA, full));
        packets.push((KNOWN_REGISTRY, known));
    }

    let tags = compound(TAGS)?;
    let mut body = Vec::new();
    VarInt(tags.len() as i32).encode(&mut body)?;
    for (name, registry) in tags.iter() {
        name.encode(&mut body)?;
        let Value::Compound(registry) = registry else {
            anyhow::bail!("invalid tag registry {name}")
        };
        let Some(Value::List(List::Compound(entries))) = registry.get("value") else {
            VarInt(0).encode(&mut body)?;
            continue;
        };
        VarInt(entries.len() as i32).encode(&mut body)?;
        for tag in entries {
            string(tag, "identifier")?.encode(&mut body)?;
            let ids = match tag.get("ids") {
                Some(Value::IntArray(ids)) => ids.as_slice(),
                Some(Value::List(List::Int(ids))) => ids.as_slice(),
                Some(Value::List(List::End)) => &[],
                _ => anyhow::bail!("invalid registry tag IDs"),
            };
            VarInt(ids.len() as i32).encode(&mut body)?;
            for id in ids {
                VarInt(*id).encode(&mut body)?;
            }
        }
    }
    packets.push((config_out::UPDATE_TAGS, body));
    packets.push((config_out::FINISH_CONFIGURATION, Vec::new()));
    Ok(packets)
}

pub(super) fn encode_nbt(value: &Compound, out: &mut Vec<u8>) -> Result<()> {
    let mut named = Vec::new();
    nbt::to_binary(value, &mut named, "")?;
    out.push(named[0]);
    out.extend_from_slice(&named[3..]);
    Ok(())
}

fn integer(value: &Compound, key: &str) -> Result<i32> {
    match value.get(key) {
        Some(Value::Int(id)) => Ok(*id),
        _ => Err(anyhow!("missing integer registry field {key}")),
    }
}

fn string<'a>(value: &'a Compound, key: &str) -> Result<&'a str> {
    match value.get(key) {
        Some(Value::String(name)) => Ok(name),
        _ => Err(anyhow!("missing string registry field {key}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_configuration_includes_registers_and_tags() {
        let frames = build_config().unwrap();
        assert!(
            frames
                .iter()
                .filter(|(id, _)| *id == config_out::REGISTRY_DATA)
                .count()
                >= 25
        );
        assert!(frames.iter().any(|(id, _)| *id == config_out::UPDATE_TAGS));
        assert_eq!(frames.last().unwrap().0, config_out::FINISH_CONFIGURATION);
    }
}
