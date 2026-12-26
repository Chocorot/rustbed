use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use anyhow::{anyhow, bail, ensure, Result};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use valence::nbt::{self, Compound, List, Value};
use valence::protocol::{Decode, Encode, PacketDecoder, PacketEncoder, VarInt};

use super::super::{read_packet, send, write};
use super::table::*;
use super::tables::{In, Out};
use super::world;

/// Tag names that 1.16 to 1.18.1 clients insist on receiving, even when empty.
const REQUIRED_TAGS: &str = include_str!("data/required_tags.txt");
/// What a client needs to hear any block from 26.4. The names are enough: the
/// client has the sounds, and one that has not goes without.
const BLOCK_SOUNDS: &str = include_str!("data/block_sound_sets.txt");
/// Listed in the data so that their tags are sent, but not synced themselves.
const TAG_ONLY: [&str; 3] = [BLOCK, "minecraft:entity_type", ITEM];
const BLOCK: &str = "minecraft:block";
const ITEM: &str = "minecraft:item";

/// A tag name and the IDs it covers.
type Tag = (String, Vec<i32>);

/// The packets that set up a client, with and without the registry contents it
/// already has.
struct Config {
    known: Vec<(i32, Vec<u8>)>,
    full: Vec<(i32, Vec<u8>)>,
}

static CONFIG: LazyLock<Mutex<HashMap<i32, Arc<Config>>>> = LazyLock::new(Mutex::default);

fn config(table: &Table) -> Result<Arc<Config>> {
    let mut cache = CONFIG.lock().unwrap();
    if let Some(config) = cache.get(&table.protocol) {
        return Ok(config.clone());
    }
    let config = Arc::new(Config {
        known: build(table, true)?,
        full: build(table, false)?,
    });
    cache.insert(table.protocol, config.clone());
    Ok(config)
}

/// Sends the registries and returns the settings the client reported on the way.
pub(super) async fn configure(
    table: &Table,
    reader: &mut (impl AsyncRead + Unpin),
    writer: &mut (impl AsyncWrite + Unpin),
    decoder: &mut PacketDecoder,
    encoder: &mut PacketEncoder,
) -> Result<Option<Vec<u8>>> {
    let mut settings = None;
    let mut known = false;
    if table.protocol >= V1_20_5 {
        send(
            writer,
            encoder,
            table.clientbound(Out::ConfigPacks)?,
            |out| {
                VarInt(table.releases.len() as i32).encode(&mut *out)?;
                for release in table.releases {
                    "minecraft".encode(&mut *out)?;
                    "core".encode(&mut *out)?;
                    release.encode(&mut *out)?;
                }
                Ok(())
            },
        )
        .await?;
        loop {
            let packet = read_packet(reader, decoder).await?;
            match table.configuration(packet.id) {
                Some(In::ConfigPacks) => {
                    known = knows_release(table, &packet.body)?;
                    break;
                }
                Some(In::ConfigSettings) => settings = Some(packet.body.to_vec()),
                Some(In::ConfigFinish) => bail!("configuration finished before registry data"),
                _ => {}
            }
        }
    }

    // 26.4.1 crashes when it shows F3 without the name of the server, so the name
    // is there before the world.
    write(encoder, table.clientbound(Out::ConfigPayload)?, |out| {
        "minecraft:brand".encode(&mut *out)?;
        crate::config::SERVER_NAME.encode(out)
    })?;
    let config = config(table)?;
    for (id, data) in if known { &config.known } else { &config.full } {
        write(encoder, *id, |out| {
            out.extend_from_slice(data);
            Ok(())
        })?;
    }
    writer.write_all(&encoder.take()).await?;
    loop {
        let packet = read_packet(reader, decoder).await?;
        match table.configuration(packet.id) {
            Some(In::ConfigFinish) => {
                ensure!(
                    packet.body.is_empty(),
                    "invalid configuration acknowledgement"
                );
                return Ok(settings);
            }
            Some(In::ConfigSettings) => settings = Some(packet.body.to_vec()),
            _ => {}
        }
    }
}

fn knows_release(table: &Table, mut body: &[u8]) -> Result<bool> {
    let count = VarInt::decode(&mut body)?.0;
    ensure!(
        (0..=table.releases.len() as i32).contains(&count),
        "unexpected configuration pack selection"
    );
    let mut known = false;
    for _ in 0..count {
        let namespace = <&str>::decode(&mut body)?;
        let name = <&str>::decode(&mut body)?;
        let version = <&str>::decode(&mut body)?;
        known |= namespace == "minecraft" && name == "core" && table.releases.contains(&version);
    }
    Ok(known)
}

fn compound(data: &[u8]) -> Result<Compound> {
    let mut named = Vec::with_capacity(data.len() + 2);
    named.extend_from_slice(&[10, 0, 0]);
    named.extend_from_slice(&data[1..]);
    Ok(nbt::from_binary(&mut named.as_slice())?.0)
}

/// The registries in one piece, as sent until 1.20.4.
pub(super) fn codec(table: &Table) -> Result<Compound> {
    let codec = compound(table.registries)?;
    if table.protocol >= V1_16_2 {
        return Ok(codec);
    }
    // 1.16 and 1.16.1 list the dimensions without numbering them.
    let mut dimensions = Vec::new();
    for entry in entries(&codec, "minecraft:dimension_type") {
        let Some(Value::Compound(element)) = entry.get("element") else {
            bail!("dimension without properties");
        };
        let mut dimension = element.clone();
        dimension.insert("name", string(entry, "name")?);
        dimensions.push(dimension);
    }
    let mut codec = Compound::new();
    codec.insert("dimension", List::Compound(dimensions));
    Ok(codec)
}

/// The properties of the overworld, sent with every join and respawn from
/// 1.16.2 to 1.18.2.
pub(super) fn overworld(table: &Table) -> Result<Compound> {
    let codec = compound(table.registries)?;
    entries(&codec, "minecraft:dimension_type")
        .iter()
        .find(|entry| string(entry, "name").is_ok_and(|name| name == world::OVERWORLD))
        .and_then(|entry| match entry.get("element") {
            Some(Value::Compound(element)) => Some(element.clone()),
            _ => None,
        })
        .ok_or_else(|| anyhow!("missing overworld properties"))
}

/// An empty registry is stored as an untyped list.
fn entries<'a>(registries: &'a Compound, name: &str) -> &'a [Compound] {
    match registries.get(name) {
        Some(Value::Compound(registry)) => match registry.get("value") {
            Some(Value::List(List::Compound(entries))) => entries,
            _ => &[],
        },
        _ => &[],
    }
}

fn build(table: &Table, known: bool) -> Result<Vec<(i32, Vec<u8>)>> {
    let mut packets = Vec::new();
    let mut features = Vec::new();
    VarInt(1).encode(&mut features)?;
    "minecraft:vanilla".encode(&mut features)?;
    packets.push((table.clientbound(Out::ConfigFeatures)?, features));

    let registry_id = table.clientbound(Out::ConfigRegistry)?;
    if table.protocol < V1_20_5 {
        let mut body = Vec::new();
        encode_nbt(&codec(table)?, &mut body)?;
        packets.push((registry_id, body));
    } else {
        let registries = compound(table.registries)?;
        for name in registries
            .keys()
            .filter(|name| !TAG_ONLY.contains(&name.as_str()))
        {
            packets.push((registry_id, registry(&registries, name, known)?));
        }
        if known && table.protocol >= V26_4 {
            packets.push((registry_id, block_sounds()?));
        }
    }

    let mut body = Vec::new();
    tags(table, &mut body)?;
    packets.push((table.clientbound(Out::ConfigTags)?, body));
    packets.push((table.clientbound(Out::ConfigFinish)?, Vec::new()));
    Ok(packets)
}

fn block_sounds() -> Result<Vec<u8>> {
    let names: Vec<_> = BLOCK_SOUNDS
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    let mut body = Vec::new();
    "minecraft:block_sound_set".encode(&mut body)?;
    VarInt(names.len() as i32).encode(&mut body)?;
    for name in names {
        format!("minecraft:{name}").encode(&mut body)?;
        false.encode(&mut body)?;
    }
    Ok(body)
}

fn registry(registries: &Compound, name: &str, known: bool) -> Result<Vec<u8>> {
    let mut entries = entries(registries, name)
        .iter()
        .map(|entry| Ok((integer(entry, "id")?, string(entry, "name")?, entry)))
        .collect::<Result<Vec<_>>>()?;
    entries.sort_unstable_by_key(|entry| entry.0);
    let mut body = Vec::new();
    name.encode(&mut body)?;
    VarInt(entries.len() as i32).encode(&mut body)?;
    for (index, (id, name, entry)) in entries.into_iter().enumerate() {
        ensure!(id == index as i32, "non-contiguous registry IDs");
        name.encode(&mut body)?;
        match entry.get("element") {
            Some(Value::Compound(element)) if !known => {
                true.encode(&mut body)?;
                encode_nbt(element, &mut body)?;
            }
            _ => false.encode(&mut body)?,
        }
    }
    Ok(body)
}

/// Writes the body of the tag packet, which is the same in play and in the
/// configuration phase. Releases before 1.17 have it in play only, without the
/// registry names.
pub(super) fn tags(table: &Table, out: &mut Vec<u8>) -> Result<()> {
    let mut registries: Vec<(String, Vec<Tag>)> = Vec::new();
    if table.protocol < V1_18_2 {
        for line in REQUIRED_TAGS.lines().filter(|line| !line.starts_with('#')) {
            let Some((registry, tag)) = line.split_once(' ') else {
                bail!("invalid required tag {line}");
            };
            let tag = (format!("minecraft:{tag}"), Vec::new());
            match registries.last_mut() {
                Some((name, tags)) if name == registry => tags.push(tag),
                _ => registries.push((registry.to_owned(), vec![tag])),
            }
        }
        // 1.16 and 1.16.1 also ask for a tag that was gone by 1.17.
        if table.protocol < V1_16_2 {
            for (_, tags) in registries.iter_mut().filter(|(name, _)| name == ITEM) {
                tags.push(("minecraft:furnace_materials".to_owned(), Vec::new()));
            }
        }
    } else {
        let bundled = compound(table.tags)?;
        for name in bundled.keys() {
            let tags = entries(&bundled, name).iter().map(|tag| {
                let ids = match tag.get("ids") {
                    Some(Value::IntArray(ids)) => ids.clone(),
                    Some(Value::List(List::Int(ids))) => ids.clone(),
                    Some(Value::List(List::End)) => Vec::new(),
                    _ => bail!("invalid registry tag IDs"),
                };
                Ok((string(tag, "identifier")?.to_owned(), ids))
            });
            registries.push((name.clone(), tags.collect::<Result<_>>()?));
        }
    }
    if !registries.iter().any(|(name, _)| name == BLOCK) {
        registries.push((BLOCK.to_owned(), Vec::new()));
    }
    for (_, tags) in registries.iter_mut().filter(|(name, _)| name == BLOCK) {
        for (tag, ids) in world::mining_tags(table) {
            match tags.iter_mut().find(|(name, _)| name == tag) {
                Some((_, known)) if known.is_empty() => *known = ids,
                Some(_) => {}
                None => tags.push((tag.to_owned(), ids)),
            }
        }
    }

    if table.protocol < V1_17 {
        // One list per registry in a fixed order. Entity types came in 1.14.
        let lists = [BLOCK, ITEM, "minecraft:fluid", "minecraft:entity_type"];
        let count = if table.protocol < V1_14 { 3 } else { 4 };
        for list in &lists[..count] {
            let found = registries.iter().find(|(name, _)| name == list);
            tag_list(found.map_or(&[], |(_, tags)| tags), out)?;
        }
        return Ok(());
    }
    VarInt(registries.len() as i32).encode(&mut *out)?;
    for (registry, tags) in registries {
        registry.encode(&mut *out)?;
        tag_list(&tags, out)?;
    }
    Ok(())
}

fn tag_list(tags: &[Tag], out: &mut Vec<u8>) -> Result<()> {
    VarInt(tags.len() as i32).encode(&mut *out)?;
    for (tag, ids) in tags {
        tag.encode(&mut *out)?;
        VarInt(ids.len() as i32).encode(&mut *out)?;
        for id in ids {
            VarInt(*id).encode(&mut *out)?;
        }
    }
    Ok(())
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

    /// Reads one list of the tag packet as it was before 1.17.
    fn list<'a>(body: &mut &'a [u8]) -> Vec<(&'a str, Vec<i32>)> {
        let count = VarInt::decode(body).unwrap().0;
        (0..count)
            .map(|_| {
                let name = <&str>::decode(body).unwrap();
                let ids = Vec::<VarInt>::decode(body).unwrap();
                (name, ids.into_iter().map(|id| id.0).collect())
            })
            .collect()
    }

    #[test]
    fn releases_before_1_17_get_unnamed_tag_lists_with_wool() {
        for (protocol, lists) in [(V1_13, 3), (V1_14, 4), (V1_16, 4), (V1_16_2, 4)] {
            let table = Table::find(protocol).unwrap();
            let mut data = Vec::new();
            tags(table, &mut data).unwrap();
            let mut body = data.as_slice();
            let found: Vec<_> = (0..lists).map(|_| list(&mut body)).collect();
            assert!(body.is_empty(), "protocol {protocol}");
            // Shears only cut wool quickly when the server names it.
            let wool = found[0].iter().find(|tag| tag.0 == "minecraft:wool");
            assert!(!wool.unwrap().1.is_empty(), "protocol {protocol}");
            // 1.16 and 1.16.1 disconnect without this one.
            let furnace = found[1]
                .iter()
                .any(|tag| tag.0 == "minecraft:furnace_materials");
            assert_eq!(furnace, protocol < V1_16_2, "protocol {protocol}");
        }
    }
}
