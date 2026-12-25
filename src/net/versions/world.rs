use std::borrow::Cow;

use anyhow::{ensure, Result};
use valence::nbt::{Compound, Value};
use valence::prelude::*;
use valence::protocol::packets::play::{ChunkDataS2c, ChunkDeltaUpdateS2c};
use valence::protocol::{Decode, Encode, PacketEncoder, VarInt, VarLong};

use super::super::{legacy, palette::Palette};
use super::config::encode_nbt;
use super::table::*;
use super::tables::{Out, BLOCKS};

pub(super) const OVERWORLD: &str = "minecraft:overworld";
const SECTION_BLOCKS: usize = 4096;
const LIGHT_SIZE: &[u8] = &[0xff; 2048];
const SECTIONS: usize = 24;
/// Worlds reach from 0 to 255 until 1.18: sixteen sections, after the four
/// that lie below zero.
const OLD_SECTIONS: usize = 16;
const BELOW_ZERO: usize = 4;

pub(super) fn state_id(table: &Table, block: BlockState) -> i32 {
    if table.protocol < V1_13 {
        return legacy::world::state(block).into();
    }
    let kind = block.to_kind();
    if kind == BlockKind::RedBed {
        let facing = match block.get(PropName::Facing) {
            Some(PropValue::South) => 1,
            Some(PropValue::West) => 2,
            Some(PropValue::East) => 3,
            _ => 0,
        };
        let foot = block.get(PropName::Part) == Some(PropValue::Foot);
        return table.beds[facing * 2 + usize::from(foot)];
    }
    let name = match kind {
        BlockKind::CaveAir | BlockKind::VoidAir => "air",
        kind => kind.to_str(),
    };
    BLOCKS
        .iter()
        .position(|known| *known == name)
        .map_or(1, |index| table.states[index]) // Keep unrecognized solid terrain visible.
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
    // Skyforge's blocks always fit a small palette, so the full block list of a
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
        ensure!(known.len() <= 256, "too many kinds of blocks in a section");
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
            0i16.encode(&mut data)?; // Skyforge's arenas have no fluid blocks.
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
        // Beds are the only blocks here that some releases draw as entities.
        let beds = if table.bed_entity < 0 {
            &[]
        } else {
            &*packet.block_entities
        };
        VarInt(beds.len() as i32).encode(&mut *out)?;
        for bed in beds {
            bed.packed_xz.encode(&mut *out)?;
            bed.y.encode(&mut *out)?;
            VarInt(table.bed_entity).encode(&mut *out)?;
            nbt(table, &bed.data, out)?;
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
            beds(table, packet, out)?;
        }
        Ok(())
    })
}

/// Colored beds became block entities in 1.12, and clients only draw the ones
/// that come with the chunk.
fn beds(table: &Table, packet: &ChunkDataS2c<'_>, out: &mut Vec<u8>) -> Result<()> {
    let beds = if table.protocol < V1_12 {
        &[]
    } else {
        &*packet.block_entities
    };
    VarInt(beds.len() as i32).encode(&mut *out)?;
    for bed in beds {
        let mut data = Compound::<String>::new();
        data.insert("id", "minecraft:bed");
        data.insert("x", packet.pos.x * 16 + i32::from(bed.packed_xz as u8 >> 4));
        data.insert("y", i32::from(bed.y));
        data.insert("z", packet.pos.z * 16 + i32::from(bed.packed_xz & 15));
        if table.protocol < V1_13 {
            data.insert("color", 14); // Red.
        }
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
    let wool: Vec<_> = BLOCKS
        .iter()
        .filter(|name| name.ends_with("_wool"))
        .copied()
        .collect();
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
    ];
    let both = [IRON, DIAMOND].concat();
    [
        ("minecraft:mineable/pickaxe", &stone[..]),
        ("minecraft:mineable/axe", &["oak_planks"]),
        ("minecraft:needs_iron_tool", IRON),
        ("minecraft:needs_diamond_tool", DIAMOND),
        ("minecraft:incorrect_for_wooden_tool", &both),
        ("minecraft:incorrect_for_gold_tool", &both),
        ("minecraft:incorrect_for_stone_tool", &both),
        ("minecraft:incorrect_for_copper_tool", &both),
        ("minecraft:incorrect_for_iron_tool", DIAMOND),
        ("minecraft:incorrect_for_diamond_tool", &[]),
        ("minecraft:incorrect_for_netherite_tool", &[]),
        ("minecraft:wool", &wool),
    ]
    .into_iter()
    .map(|(tag, names)| {
        let ids = BLOCKS.iter().zip(table.blocks);
        let ids = ids.filter(|(name, _)| names.contains(name));
        (tag, ids.map(|(_, id)| *id).collect())
    })
    .collect()
}
