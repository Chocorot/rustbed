//! Sponge schematics, version 2 and 3, as WorldEdit saves them. The signs in
//! them work as in a world.

use anyhow::{bail, ensure, Context, Result};
use valence::nbt::{Compound, Value};
use valence::prelude::*;

use super::convert;
use super::files;
use super::nbt::{child, compounds, int};
use super::source::Source;
use super::world::add_block_entity;

/// The height that the lowest block of a schematic is put at.
const FLOOR: i32 = 40;
const MAX_VOLUME: usize = 48 << 20;

pub fn read(data: &[u8]) -> Result<Source> {
    let root = files::nbt_file(data).context("not a schematic")?;
    // Version 3 puts everything into one more compound.
    let root = child(&root, "Schematic").unwrap_or(&root);
    let version = int(root, "Version").context("not a Sponge schematic")?;
    ensure!(
        version == 2 || version == 3,
        "schematic version {version} is not supported: save it as version 2 or 3"
    );
    let size = |key| int(root, key).map(|value| value as u16 as usize);
    let (Some(width), Some(height), Some(length)) = (size("Width"), size("Height"), size("Length"))
    else {
        bail!("the schematic has no size");
    };
    let volume = width.saturating_mul(height).saturating_mul(length);
    ensure!(
        (1..=MAX_VOLUME).contains(&volume) && height <= 256 - FLOOR as usize,
        "the schematic is too large: {width} by {height} by {length}"
    );

    let blocks = match version {
        3 => child(root, "Blocks").context("the schematic has no blocks")?,
        _ => root,
    };
    let palette = child(blocks, "Palette").context("the schematic has no palette")?;
    ensure!(palette.len() <= 65_536, "the palette is too large");
    let mut states = vec![None; palette.len()];
    for (name, number) in palette.iter() {
        let number = match number {
            Value::Int(number) => usize::try_from(*number).ok(),
            _ => None,
        };
        let slot = number.and_then(|number| states.get_mut(number));
        *slot.context("bad palette number")? = Some(named(name));
    }
    let key = if version == 3 { "Data" } else { "BlockData" };
    let bytes = match blocks.get(key) {
        Some(Value::ByteArray(bytes)) => bytes,
        _ => bail!("the schematic has no block data"),
    };

    let mut source = Source::default();
    source.data_version = int(root, "DataVersion").unwrap_or(0);
    // Centred on the middle of the world.
    let origin = BlockPos::new(-(width as i32) / 2, FLOOR, -(length as i32) / 2);
    let at = |x: usize, y: usize, z: usize| {
        BlockPos::new(
            origin.x + x as i32,
            origin.y + y as i32,
            origin.z + z as i32,
        )
    };
    let mut bytes = bytes.iter().map(|&byte| byte as u8);
    for index in 0..volume {
        let entry = states
            .get(varint(&mut bytes)?)
            .and_then(Option::as_ref)
            .context("bad palette index")?;
        let (name, state, stand_in) = entry;
        if let Some(stand_in) = *stand_in {
            *source.replaced.entry((name.clone(), stand_in)).or_insert(0) += 1;
        }
        if !state.is_air() {
            let (x, z, y) = (
                index % width,
                index / width % length,
                index / width / length,
            );
            source.set(at(x, y, z), *state)?;
        }
    }
    for entity in compounds(blocks, "BlockEntities") {
        let Some(Value::IntArray(pos)) = entity.get("Pos") else {
            continue;
        };
        let &[x, y, z] = pos.as_slice() else {
            continue;
        };
        if x < 0 || y < 0 || z < 0 || y >= height as i32 || x >= width as i32 || z >= length as i32
        {
            continue;
        }
        let pos = at(x as usize, y as usize, z as usize);
        // Version 3 keeps the data apart from the place and the type.
        let data: &Compound = child(entity, "Data").unwrap_or(entity);
        add_block_entity(&mut source, pos, data)?;
    }
    ensure!(!source.is_empty(), "the schematic is empty");
    Ok(source)
}

/// A block written as `minecraft:oak_stairs[facing=east,half=top]`.
fn named(text: &str) -> (String, BlockState, Option<&'static str>) {
    let (name, rest) = text.split_once('[').unwrap_or((text, ""));
    let properties = rest
        .trim_end_matches(']')
        .split(',')
        .filter_map(|pair| pair.split_once('='));
    let (state, stand_in) = convert::block(name, properties);
    (name.chars().take(64).collect(), state, stand_in)
}

fn varint(bytes: &mut impl Iterator<Item = u8>) -> Result<usize> {
    let mut value = 0;
    for shift in (0..28).step_by(7) {
        let byte = bytes.next().context("the block data is cut off")?;
        value |= usize::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    bail!("the block data is broken")
}
