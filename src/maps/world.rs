//! A Java world folder, saved by 1.18 or newer. Only the overworld's blocks and
//! block entities are read, and nothing is ever written.

use anyhow::{bail, ensure, Context, Result};
use valence::nbt::{Compound, List, Value};
use valence::prelude::*;

use super::convert;
use super::files::{self, Files, Packing};
use super::nbt::{child, compounds, int, string};
use super::source::{Sign, Source};

/// The first data version of 1.18, whose chunks look as they do today.
pub const OLDEST: i64 = 2860;
const TOO_OLD: &str = "saved by a Minecraft older than 1.18: open the world in a newer \
                       Minecraft (1.18 or later) with Edit, Optimize World, then copy \
                       it here again";
/// Where the overworld's region files are: since 26.1, and before.
const LAYOUTS: [&str; 2] = ["dimensions/minecraft/overworld/region", "region"];
const SECTOR: usize = 4096;
/// The most chunks with anything in them.
const MAX_CHUNKS: usize = 4096;

/// Whether the folder looks like a world.
pub fn is_world(files: &Files) -> Result<bool> {
    Ok(files.list("")?.iter().any(|name| name == "level.dat")
        || LAYOUTS
            .iter()
            .any(|layout| files.list(layout).is_ok_and(|names| !names.is_empty())))
}

pub fn read(files: &Files) -> Result<Source> {
    if let Some(level) = files.read("level.dat")? {
        let level = files::nbt_file(&level).context("level.dat is broken")?;
        let version = child(&level, "Data").and_then(|data| int(data, "DataVersion"));
        ensure!(version.is_none_or(|version| version >= OLDEST), TOO_OLD);
    }
    let mut source = Source::default();
    let mut chunks = 0;
    let mut broken = 0;
    for layout in LAYOUTS {
        let names = files.list(layout)?;
        let regions: Vec<_> = names
            .iter()
            .filter_map(|name| Some((name, region_position(name)?)))
            .collect();
        ensure!(regions.len() <= 64, "too many region files");
        for &(name, origin) in &regions {
            let path = format!("{layout}/{name}");
            let data = files.read(&path)?.context("a region file vanished")?;
            if data.is_empty() {
                continue;
            }
            ensure!(data.len() >= 2 * SECTOR, "{path} is cut off");
            for index in 0..1024 {
                let pos = [origin[0] * 32 + index % 32, origin[1] * 32 + index / 32];
                match chunk_data(&data, index as usize) {
                    Ok(None) => {}
                    Ok(Some((bytes, packing))) => {
                        let loaded = files::nbt(bytes, packing)
                            .and_then(|chunk| read_chunk(&chunk, pos, &mut source));
                        match loaded {
                            Ok(true) => chunks += 1,
                            Ok(false) => {}
                            Err(error) if fatal(&error) => return Err(error),
                            Err(error) => {
                                broken += 1;
                                if broken <= 3 {
                                    source.notes.push(format!("chunk {pos:?}: {error:#}"));
                                }
                            }
                        }
                    }
                    Err(error) => {
                        broken += 1;
                        if broken <= 3 {
                            source.notes.push(format!("chunk {pos:?}: {error:#}"));
                        }
                    }
                }
                ensure!(
                    chunks <= MAX_CHUNKS,
                    "more than {MAX_CHUNKS} chunks with blocks: build the map in an empty \
                     (void) world"
                );
            }
        }
        // A world that was upgraded may keep its old folder beside the new one.
        if !regions.is_empty() {
            break;
        }
    }
    if broken > 0 {
        source
            .notes
            .push(format!("{broken} chunks are broken and were left out"));
    }
    // Why a chunk was left out may be why nothing is left.
    ensure!(
        !source.is_empty(),
        "no blocks found in the overworld. {}",
        source.notes.join("; ")
    );
    Ok(source)
}

/// Errors that make the whole map unusable, not just a chunk of it.
fn fatal(error: &anyhow::Error) -> bool {
    let text = error.to_string();
    text.contains("more than") || text.starts_with("too many")
}

/// The region that a file name such as `r.-1.0.mca` stands for.
fn region_position(name: &str) -> Option<[i32; 2]> {
    let (x, z) = name
        .strip_prefix("r.")?
        .strip_suffix(".mca")?
        .split_once('.')?;
    let within = |value: &str| value.parse::<i32>().ok().filter(|v| v.abs() < 1000);
    Some([within(x)?, within(z)?])
}

/// The packed data of one chunk of a region file, if it has that chunk.
fn chunk_data(region: &[u8], index: usize) -> Result<Option<(&[u8], Packing)>> {
    let entry = &region[index * 4..index * 4 + 4];
    let sector = u32::from_be_bytes([0, entry[0], entry[1], entry[2]]) as usize;
    if sector == 0 && entry[3] == 0 {
        return Ok(None);
    }
    ensure!(sector >= 2, "points into the header");
    let start = sector * SECTOR;
    let header = region.get(start..start + 5).context("lies past the end")?;
    let length = u32::from_be_bytes(header[..4].try_into().expect("four bytes")) as usize;
    ensure!(length >= 1, "is empty");
    let data = region
        .get(start + 5..start + 4 + length)
        .context("is cut off")?;
    let packing = match header[4] {
        1 => Packing::Gzip,
        2 => Packing::Zlib,
        3 => Packing::Plain,
        4 => bail!("is packed with LZ4: set region-file-compression=deflate and save again"),
        other if other >= 128 => bail!("is too large for a region file"),
        other => bail!("has unknown compression {other}"),
    };
    Ok(Some((data, packing)))
}

/// Takes the blocks of one chunk. Returns whether there were any.
fn read_chunk(chunk: &Compound, at: [i32; 2], source: &mut Source) -> Result<bool> {
    let version = int(chunk, "DataVersion").unwrap_or(0);
    ensure!(version >= OLDEST, TOO_OLD);
    source.data_version = version;
    let mut any = false;
    for section in compounds(chunk, "sections") {
        let Some(y) = int(section, "Y").filter(|y| (-8..32).contains(y)) else {
            continue;
        };
        let Some(states) = child(section, "block_states") else {
            continue;
        };
        any |= read_section(states, [at[0], y as i32, at[1]], source)?;
    }
    if any {
        for data in compounds(chunk, "block_entities") {
            read_block_entity(data, at, source)?;
        }
    }
    Ok(any)
}

/// The blocks that a section's numbers stand for: each as a name and its
/// properties. Releases up to 1.21 write `Name` and `Properties`. Newer ones
/// write `id` and `properties`, or only the name; a list of names alone is a
/// list of strings, and a mixed one wraps the names as `{"": name}`.
fn palette(states: &Compound) -> Vec<(&str, Option<&Compound>, bool)> {
    match states.get("palette") {
        Some(Value::List(List::String(names))) => names
            .iter()
            .map(|name| (name.as_str(), None, true))
            .collect(),
        Some(Value::List(List::Compound(entries))) => entries
            .iter()
            .map(|entry| {
                let name = ["Name", "id", ""].iter().find_map(|key| string(entry, key));
                let properties = child(entry, "Properties").or_else(|| child(entry, "properties"));
                let newer = entry.get("Name").is_none();
                (name.unwrap_or("minecraft:air"), properties, newer)
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn read_section(states: &Compound, at: [i32; 3], source: &mut Source) -> Result<bool> {
    let palette = palette(states);
    ensure!(!palette.is_empty() && palette.len() <= 4096, "bad palette");
    let palette: Vec<_> = palette
        .into_iter()
        .map(|(name, properties, newer)| {
            let properties = properties.into_iter().flatten();
            let properties = properties.filter_map(|(key, value)| match value {
                Value::String(value) => Some((key.as_str(), value.as_str())),
                _ => None,
            });
            // The newest releases leave out what is as usual, and turned what
            // is usual for standing signs and banners around.
            let turned = newer && (name.ends_with("_sign") || name.ends_with("_banner"));
            let usual = turned.then_some(("rotation", "8"));
            let (state, stand_in) = convert::block(name, usual.into_iter().chain(properties));
            (name, state, stand_in)
        })
        .collect();
    if palette.iter().all(|(_, state, _)| state.is_air()) {
        return Ok(false);
    }
    let words: &[i64] = match states.get("data") {
        Some(Value::LongArray(words)) => words,
        _ => &[],
    };
    let bits = (usize::BITS - (palette.len() - 1).leading_zeros()).max(4) as usize;
    let per_word = 64 / bits;
    if palette.len() > 1 {
        ensure!(
            words.len() >= 4096usize.div_ceil(per_word),
            "a section is cut off"
        );
    }
    let mut any = false;
    for index in 0..4096 {
        let entry = if palette.len() == 1 {
            0
        } else {
            (words[index / per_word] as u64 >> (index % per_word * bits)) as usize
                & ((1 << bits) - 1)
        };
        let &(name, state, stand_in) = palette.get(entry).context("bad palette index")?;
        if let Some(stand_in) = stand_in {
            let key = (name.chars().take(64).collect(), stand_in);
            *source.replaced.entry(key).or_insert(0) += 1;
        }
        if !state.is_air() {
            let index = index as i32;
            let pos = BlockPos::new(
                at[0] * 16 + (index & 15),
                at[1] * 16 + (index >> 8),
                at[2] * 16 + (index >> 4 & 15),
            );
            source.set(pos, state)?;
            any = true;
        }
    }
    Ok(any)
}

fn read_block_entity(data: &Compound, chunk: [i32; 2], source: &mut Source) -> Result<()> {
    let (Some(x), Some(y), Some(z)) = (int(data, "x"), int(data, "y"), int(data, "z")) else {
        return Ok(());
    };
    // A block entity belongs inside its chunk; one that says otherwise is junk.
    if x.div_euclid(16) != i64::from(chunk[0]) || z.div_euclid(16) != i64::from(chunk[1]) {
        return Ok(());
    }
    if !(-128..512).contains(&y) {
        return Ok(());
    }
    let pos = BlockPos::new(x as i32, y as i32, z as i32);
    add_block_entity(source, pos, data)
}

/// Notes a sign, or keeps what else there is to see.
pub fn add_block_entity(source: &mut Source, pos: BlockPos, data: &Compound) -> Result<()> {
    let state = source.blocks.get(pos);
    if convert::is_sign(state) {
        source.sign(Sign {
            pos,
            yaw: convert::sign_yaw(state),
            lines: convert::sign_lines(data, source.data_version),
        })?;
    }
    if let Some(kept) = convert::block_entity(state, data, source.data_version) {
        source.entities.insert(pos, kept);
    }
    Ok(())
}
