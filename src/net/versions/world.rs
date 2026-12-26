use std::borrow::Cow;

use anyhow::{ensure, Result};
use valence::nbt::{Compound, Value};
use valence::prelude::*;
use valence::protocol::packets::play::{ChunkDataS2c, ChunkDeltaUpdateS2c};
use valence::protocol::{Decode, Encode, PacketEncoder, VarInt, VarLong};

use super::super::palette::Palette;
use super::block_entities;
use super::config::encode_nbt;
use super::table::*;
use super::tables::Out;
use crate::game::{items, mining};

pub(super) const OVERWORLD: &str = "minecraft:overworld";
const SECTION_BLOCKS: usize = 4096;
const LIGHT_SIZE: &[u8] = &[0xff; 2048];
const SECTIONS: usize = 24;
/// Worlds reach from 0 to 255 until 1.18: sixteen sections, after the four
/// that lie below zero.
const OLD_SECTIONS: usize = 16;
const BELOW_ZERO: usize = 4;

pub(super) fn state_id(table: &Table, block: BlockState) -> i32 {
    table.state(block)
}

fn raw_state(table: &Table, id: u64) -> i32 {
    u16::try_from(id)
        .ok()
        .and_then(BlockState::from_raw)
        .map_or(state_id(table, BlockState::STONE), |state| {
            state_id(table, state)
        })
}

/// Before 1.16, values may start in one word and end in the next.
fn pack(values: impl Iterator<Item = u64>, bits: usize, straddle: bool) -> Vec<u64> {
    let mut words = vec![0u64];
    let mut used = 0;
    for value in values {
        if used == 64 || (!straddle && used + bits > 64) {
            words.push(0);
            used = 0;
        }
        let last = words.len() - 1;
        words[last] |= value << used;
        if used + bits > 64 {
            words.push(value >> (64 - used));
            used = used + bits - 64;
        } else {
            used += bits;
        }
    }
    words
}

fn blocks(table: &Table, palette: &Palette, out: &mut Vec<u8>) -> Result<()> {
    let single = palette.bits == 0;
    if single && table.protocol >= V1_18 {
        0u8.encode(&mut *out)?;
        VarInt(raw_state(table, palette.at(0)?)).encode(&mut *out)?;
        if table.protocol < V1_21_5 {
            VarInt(0).encode(out)?;
        }
        return Ok(());
    }
    // Rustbed's blocks always fit a small palette, so the full block list of a
    // release is never needed.
    let mut known = palette.values.clone();
    let direct = known.is_empty();
    if direct {
        for index in 0..SECTION_BLOCKS {
            let value = palette.at(index)?;
            if !known.contains(&value) {
                known.push(value);
            }
        }
    }
    let words = if !single && !direct && table.protocol >= V1_16 {
        Cow::Borrowed(&palette.words)
    } else {
        let mut indices = Vec::with_capacity(SECTION_BLOCKS);
        for index in 0..SECTION_BLOCKS {
            indices.push(if single {
                0
            } else if direct {
                let value = palette.at(index)?;
                known.iter().position(|entry| *entry == value).unwrap_or(0) as u64
            } else {
                palette.raw(index)
            });
        }
        let bits = bits(palette, &known);
        Cow::Owned(pack(indices.into_iter(), bits, table.protocol < V1_16))
    };
    (bits(palette, &known) as u8).encode(&mut *out)?;
    VarInt(known.len() as i32).encode(&mut *out)?;
    for value in &known {
        VarInt(raw_state(table, *value)).encode(&mut *out)?;
    }
    if table.protocol < V1_21_5 {
        VarInt(words.len() as i32).encode(&mut *out)?;
    }
    for word in words.iter() {
        word.encode(&mut *out)?;
    }
    Ok(())
}

fn bits(palette: &Palette, known: &[u64]) -> usize {
    if palette.values.is_empty() {
        (usize::BITS - (known.len() - 1).leading_zeros()).max(4) as usize
    } else {
        usize::from(palette.bits).max(4)
    }
}

pub(super) fn chunk(
    table: &Table,
    packet: ChunkDataS2c<'_>,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let mut sections = Vec::with_capacity(SECTIONS);
    let mut body = packet.blocks_and_biomes;
    for _ in 0..SECTIONS {
        let count = i16::decode(&mut body)?;
        let states = Palette::read(&mut body, 8, SECTION_BLOCKS)?;
        Palette::read(&mut body, 3, 64)?;
        sections.push((count, states));
    }
    ensure!(body.is_empty(), "unexpected overworld chunk height");
    if table.protocol < V1_18 {
        return old_chunk(table, &packet, &sections, encoder);
    }

    let mut data = Vec::new();
    for (count, states) in &sections {
        count.encode(&mut data)?;
        if table.protocol >= V26_1 {
            fluids(states)?.encode(&mut data)?;
        }
        blocks(table, states, &mut data)?;
        0u8.encode(&mut data)?;
        VarInt(table.plains).encode(&mut data)?;
        if table.protocol < V1_21_5 {
            VarInt(0).encode(&mut data)?;
        }
    }
    table.write(encoder, Out::Chunk, |out| {
        packet.pos.x.encode(&mut *out)?;
        packet.pos.z.encode(&mut *out)?;
        heightmaps(table, &packet.heightmaps, out)?;
        data.as_slice().encode(&mut *out)?;
        let states: Vec<_> = sections.iter().map(|(_, states)| states).collect();
        let found: Vec<_> = block_entities::find(&packet, &states)?
            .into_iter()
            .filter_map(|found| Some((block_entities::type_id(table, found.kind)?, found)))
            .collect();
        VarInt(found.len() as i32).encode(&mut *out)?;
        for (id, found) in found {
            found.packed_xz.encode(&mut *out)?;
            (found.position.y as i16).encode(&mut *out)?;
            VarInt(id).encode(&mut *out)?;
            nbt(table, &block_entities::data(table.protocol, &found), out)?;
        }
        if table.protocol < V1_20 {
            true.encode(&mut *out)?; // Trust the light at the edges.
        }
        light(table, SECTIONS + 2, out)
    })
}

pub(super) fn nbt(table: &Table, value: &Compound, out: &mut Vec<u8>) -> Result<()> {
    if table.protocol < V1_20_2 {
        value.encode(out)
    } else {
        encode_nbt(value, out)
    }
}

fn heightmaps(table: &Table, heightmaps: &Compound, out: &mut Vec<u8>) -> Result<()> {
    if table.protocol < V1_21_5 {
        return nbt(table, heightmaps, out);
    }
    let found: Vec<_> = [("WORLD_SURFACE", 1), ("MOTION_BLOCKING", 4)]
        .iter()
        .filter_map(|(key, id)| match heightmaps.get(*key) {
            Some(Value::LongArray(values)) => Some((*id, values)),
            _ => None,
        })
        .collect();
    VarInt(found.len() as i32).encode(&mut *out)?;
    for (id, values) in found {
        VarInt(id).encode(&mut *out)?;
        values.encode(&mut *out)?;
    }
    Ok(())
}

/// Full sky light everywhere and no light from blocks. One more section above
/// and below the world is lit too.
fn light(table: &Table, sections: usize, out: &mut Vec<u8>) -> Result<()> {
    let mask = (1u64 << sections) - 1;
    // Sky light, block light, no sky light, no block light.
    for mask in [mask, 0, 0, mask] {
        if table.protocol < V1_17 {
            VarInt(mask as i32).encode(&mut *out)?;
        } else if table.protocol < V26_3 {
            VarInt(i32::from(mask != 0)).encode(&mut *out)?;
            if mask != 0 {
                mask.encode(&mut *out)?;
            }
        } else {
            // Little-endian bytes, one bit per section.
            let bytes = mask.to_le_bytes();
            let used = (64 - mask.leading_zeros() as usize).div_ceil(8);
            bytes[..used].encode(&mut *out)?;
        }
    }
    if table.protocol >= V1_17 {
        VarInt(sections as i32).encode(&mut *out)?;
    }
    for _ in 0..sections {
        LIGHT_SIZE.encode(&mut *out)?;
    }
    if table.protocol >= V1_17 {
        VarInt(0).encode(out)?;
    }
    Ok(())
}

fn old_chunk(
    table: &Table,
    packet: &ChunkDataS2c<'_>,
    sections: &[(i16, Palette)],
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let mut mask = 0u32;
    let mut data = Vec::new();
    for (index, (count, states)) in sections[BELOW_ZERO..][..OLD_SECTIONS].iter().enumerate() {
        if *count == 0 {
            continue;
        }
        mask |= 1 << index;
        if table.protocol >= V1_14 {
            count.encode(&mut data)?;
        }
        blocks(table, states, &mut data)?;
        if table.protocol < V1_14 {
            data.extend_from_slice(&[0; 2048]);
            data.extend_from_slice(LIGHT_SIZE);
        }
    }
    if table.protocol < V1_13 {
        data.extend_from_slice(&[table.plains as u8; 256]);
    } else if table.protocol < V1_15 {
        for _ in 0..256 {
            table.plains.encode(&mut data)?;
        }
    }

    if table.protocol >= V1_14 {
        table.write(encoder, Out::Light, |out| {
            VarInt(packet.pos.x).encode(&mut *out)?;
            VarInt(packet.pos.z).encode(&mut *out)?;
            if table.protocol >= V1_16 {
                true.encode(&mut *out)?; // Trust the light at the edges.
            }
            light(table, OLD_SECTIONS + 2, out)
        })?;
    }
    table.write(encoder, Out::Chunk, |out| {
        packet.pos.x.encode(&mut *out)?;
        packet.pos.z.encode(&mut *out)?;
        if table.protocol < V1_17 {
            true.encode(&mut *out)?; // A whole chunk, not an update.
            if table.protocol >= V1_16 && table.protocol < V1_16_2 {
                true.encode(&mut *out)?; // Forget what was there.
            }
            VarInt(mask as i32).encode(&mut *out)?;
        } else {
            VarInt(1).encode(&mut *out)?;
            u64::from(mask).encode(&mut *out)?;
        }
        if table.protocol >= V1_14 {
            Compound::<String>::new().encode(&mut *out)?; // The client computes missing heightmaps.
        }
        if table.protocol >= V1_16_2 {
            VarInt(1024).encode(&mut *out)?;
            for _ in 0..1024 {
                VarInt(table.plains).encode(&mut *out)?;
            }
        } else if table.protocol >= V1_15 {
            for _ in 0..1024 {
                table.plains.encode(&mut *out)?;
            }
        }
        data.as_slice().encode(&mut *out)?;
        if table.protocol >= V1_9_3 {
            old_entities(table, packet, sections, out)?;
        }
        Ok(())
    })?;
    if table.protocol < V1_9_3 {
        let states: Vec<_> = sections.iter().map(|(_, states)| states).collect();
        for found in block_entities::find(packet, &states)? {
            if visible(table, found.position.y) {
                block_entities::send_old(table.protocol, &found, encoder)?;
            }
        }
    }
    Ok(())
}

/// How many blocks of a section hold water or lava, which 26.x counts.
fn fluids(states: &Palette) -> Result<i16> {
    let holds = |value: u64| {
        let state = u16::try_from(value).ok().and_then(BlockState::from_raw);
        state.is_some_and(|state| {
            matches!(
                state.to_kind(),
                BlockKind::Water
                    | BlockKind::Lava
                    | BlockKind::BubbleColumn
                    | BlockKind::Kelp
                    | BlockKind::KelpPlant
                    | BlockKind::Seagrass
                    | BlockKind::TallSeagrass
            ) || state.get(PropName::Waterlogged) == Some(PropValue::True)
        })
    };
    // Most sections have no fluid in their palette at all.
    if !states.values.is_empty() && !states.values.iter().any(|value| holds(*value)) {
        return Ok(0);
    }
    let mut count = 0;
    for index in 0..SECTION_BLOCKS {
        count += i16::from(holds(states.at(index)?));
    }
    Ok(count)
}

/// The block entities inside the chunk, then those releases before 1.9.3 get in
/// packets of their own.
fn old_entities(
    table: &Table,
    packet: &ChunkDataS2c<'_>,
    sections: &[(i16, Palette)],
    out: &mut Vec<u8>,
) -> Result<()> {
    let states: Vec<_> = sections.iter().map(|(_, states)| states).collect();
    let found = block_entities::find(packet, &states)?;
    let found: Vec<_> = found
        .iter()
        .filter(|found| visible(table, found.position.y))
        .filter_map(|found| block_entities::old_data(table.protocol, found))
        .collect();
    VarInt(found.len() as i32).encode(&mut *out)?;
    for data in found {
        data.encode(&mut *out)?;
    }
    Ok(())
}

/// Positions outside the world cannot be sent to releases before 1.18.
fn visible(table: &Table, y: i32) -> bool {
    table.protocol >= V1_18 || (0..256).contains(&y)
}

pub(super) fn change(
    table: &Table,
    position: BlockPos,
    block: BlockState,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    if !visible(table, position.y) {
        return Ok(());
    }
    table.write(encoder, Out::Block, |out| {
        table.position(position, out)?;
        VarInt(state_id(table, block)).encode(out)
    })
}

pub(super) fn changes(
    table: &Table,
    packet: ChunkDeltaUpdateS2c<'_>,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let bottom = packet.chunk_sect_pos.y * 16;
    if !visible(table, bottom) {
        return Ok(());
    }
    table.write(encoder, Out::Blocks, |out| {
        if table.protocol < V1_16_2 {
            packet.chunk_sect_pos.x.encode(&mut *out)?;
            packet.chunk_sect_pos.z.encode(&mut *out)?;
        } else {
            packet.chunk_sect_pos.encode(&mut *out)?;
            if table.protocol < V1_20 {
                true.encode(&mut *out)?; // Everything is fully lit, so nothing to recompute.
            }
        }
        VarInt(packet.blocks.len() as i32).encode(&mut *out)?;
        for block in packet.blocks.iter() {
            let id = raw_state(table, u64::from(block.block_state()));
            if table.protocol < V1_16_2 {
                (block.off_x() << 4 | block.off_z()).encode(&mut *out)?;
                (bottom as u8 + block.off_y()).encode(&mut *out)?;
                VarInt(id).encode(&mut *out)?;
                continue;
            }
            let local = (i64::from(block.off_x()) << 8)
                | (i64::from(block.off_z()) << 4)
                | i64::from(block.off_y());
            VarLong(i64::from(id) << 12 | local).encode(&mut *out)?;
        }
        Ok(())
    })
}

/// Blocks a tool mines faster or is needed for. Since 1.17 clients learn this
/// from the server, and mine at bare-hand speed without it.
pub(super) fn mining_tags(table: &Table) -> Vec<(&'static str, Vec<i32>)> {
    const IRON: &[&str] = &["gold_block", "diamond_block", "emerald_block"];
    const DIAMOND: &[&str] = &["obsidian"];
    let wool: Vec<_> = blocks_named(|name| name.ends_with("_wool"));
    let stone = [
        "smooth_stone",
        "cobblestone",
        "gold_block",
        "obsidian",
        "diamond_block",
        "stone_bricks",
        "emerald_block",
        "terracotta",
        "stone",
        "end_stone",
    ];
    // What players can place, and what maps are made of.
    let mined = |tool: &str, more: &[&str]| -> Vec<_> {
        BlockKind::ALL
            .into_iter()
            .filter(|kind| {
                let placed = items::placed_block(kind.to_item_kind()).is_some();
                (placed && mining::fitting(*kind) == Some(tool)) || more.contains(&kind.to_str())
            })
            .collect()
    };
    let both = [IRON, DIAMOND].concat();
    [
        ("minecraft:needs_iron_tool", IRON),
        ("minecraft:needs_diamond_tool", DIAMOND),
        ("minecraft:incorrect_for_wooden_tool", &both),
        ("minecraft:incorrect_for_gold_tool", &both),
        ("minecraft:incorrect_for_stone_tool", &both),
        ("minecraft:incorrect_for_copper_tool", &both),
        ("minecraft:incorrect_for_iron_tool", DIAMOND),
        ("minecraft:incorrect_for_diamond_tool", &[]),
        ("minecraft:incorrect_for_netherite_tool", &[]),
    ]
    .into_iter()
    .map(|(tag, names)| (tag, blocks_named(|name| names.contains(&name))))
    .chain([
        ("minecraft:mineable/pickaxe", mined("pickaxe", &stone)),
        ("minecraft:mineable/axe", mined("axe", &[])),
        ("minecraft:mineable/shovel", mined("shovel", &[])),
        ("minecraft:wool", wool),
    ])
    .map(|(tag, blocks)| {
        let ids = &table.ids.get().blocks;
        let ids = blocks
            .iter()
            .filter_map(|block| ids.get(usize::from(block.to_raw())).copied());
        (tag, ids.collect())
    })
    .collect()
}

fn blocks_named(keep: impl Fn(&str) -> bool) -> Vec<BlockKind> {
    BlockKind::ALL
        .into_iter()
        .filter(|kind| keep(kind.to_str()))
        .collect()
}
