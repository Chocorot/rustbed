use anyhow::{ensure, Result};
use valence::nbt::Value;
use valence::prelude::*;
use valence::protocol::packets::play::{ChunkDataS2c, ChunkDeltaUpdateS2c};
use valence::protocol::{Decode, Encode, PacketEncoder, VarInt, VarLong};

use super::super::{palette::Palette, write};
use super::ids::play_out;

pub(super) const OVERWORLD: &str = "minecraft:overworld";
const PLAINS: i32 = 42;
const SECTION_BLOCKS: usize = 4096;
const LIGHT_SIZE: &[u8] = &[0xff; 2048];
const SECTIONS: usize = 24;

pub(super) fn state_id(block: BlockState) -> u32 {
    match block {
        BlockState::AIR => 0,
        BlockState::CAVE_AIR => 19479,
        BlockState::VOID_AIR => 19478,
        BlockState::SMOOTH_STONE => 16146,
        BlockState::COBBLESTONE => 14,
        BlockState::OAK_PLANKS => 15,
        BlockState::RED_WOOL => 2423,
        BlockState::BLUE_WOOL => 2420,
        BlockState::LIME_WOOL => 2414,
        BlockState::YELLOW_WOOL => 2413,
        BlockState::CYAN_WOOL => 2418,
        BlockState::WHITE_WOOL => 2409,
        BlockState::PINK_WOOL => 2415,
        BlockState::GRAY_WOOL => 2416,
        BlockState::GOLD_BLOCK => 3830,
        BlockState::OBSIDIAN => 4925,
        BlockState::DIAMOND_BLOCK => 6865,
        BlockState::STONE_BRICKS => 9901,
        BlockState::EMERALD_BLOCK => 11882,
        BlockState::TERRACOTTA => 15172,
        bed if bed.to_kind() == BlockKind::RedBed => {
            let base = match bed.get(PropName::Facing) {
                Some(PropValue::South) => 2260,
                Some(PropValue::West) => 2264,
                Some(PropValue::East) => 2268,
                _ => 2256,
            };
            base + u32::from(bed.get(PropName::Part) == Some(PropValue::Foot))
        }
        _ => 1, // Keep any unrecognized solid terrain visible.
    }
}

fn raw_state(id: u64) -> u32 {
    u16::try_from(id)
        .ok()
        .and_then(BlockState::from_raw)
        .map_or(1, state_id)
}

fn blocks(out: &mut Vec<u8>, palette: &Palette) -> Result<()> {
    if palette.bits == 0 {
        0u8.encode(&mut *out)?;
        return VarInt(raw_state(palette.at(0)?) as i32).encode(out);
    }
    // These arenas have small palettes. Keeping their palette indices lets us
    // preserve every block position while only translating the actual states.
    if !palette.values.is_empty() {
        palette.bits.encode(&mut *out)?;
        VarInt(palette.values.len() as i32).encode(&mut *out)?;
        for id in &palette.values {
            VarInt(raw_state(*id) as i32).encode(&mut *out)?;
        }
        for word in &palette.words {
            word.encode(&mut *out)?;
        }
        return Ok(());
    }

    const BITS: usize = 16;
    (BITS as u8).encode(&mut *out)?;
    for start in (0..SECTION_BLOCKS).step_by(64 / BITS) {
        let mut packed = 0u64;
        for index in 0..64 / BITS {
            packed |= u64::from(raw_state(palette.at(start + index)?)) << (index * BITS);
        }
        packed.encode(&mut *out)?;
    }
    Ok(())
}

pub(super) fn chunk(packet: ChunkDataS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    let mut data = Vec::new();
    let mut body = packet.blocks_and_biomes;
    for _ in 0..SECTIONS {
        let count = i16::decode(&mut body)?;
        let states = Palette::read(&mut body, 8, SECTION_BLOCKS)?;
        Palette::read(&mut body, 3, 64)?;
        count.encode(&mut data)?;
        0i16.encode(&mut data)?; // Skyforge's arenas have no fluid blocks.
        blocks(&mut data, &states)?;
        0u8.encode(&mut data)?;
        VarInt(PLAINS).encode(&mut data)?;
    }
    ensure!(body.is_empty(), "unexpected overworld chunk height");

    write(encoder, play_out::LEVEL_CHUNK_WITH_LIGHT, |out| {
        packet.pos.x.encode(&mut *out)?;
        packet.pos.z.encode(&mut *out)?;
        let found: Vec<_> = [("WORLD_SURFACE", 1), ("MOTION_BLOCKING", 4)]
            .iter()
            .filter_map(|(key, id)| match packet.heightmaps.get(*key) {
                Some(Value::LongArray(values)) => Some((*id, values)),
                _ => None,
            })
            .collect();
        VarInt(found.len() as i32).encode(&mut *out)?;
        for (id, values) in found {
            VarInt(id).encode(&mut *out)?;
            VarInt(values.len() as i32).encode(&mut *out)?;
            for value in values {
                value.encode(&mut *out)?;
            }
        }
        data.as_slice().encode(&mut *out)?;
        VarInt(0).encode(&mut *out)?; // No block entities in the Skyforge arenas.
                                      // Light masks are little-endian byte arrays, one bit per section.
        let mask = ((1u32 << (SECTIONS + 2)) - 1).to_le_bytes();
        mask.as_slice().encode(&mut *out)?;
        VarInt(0).encode(&mut *out)?; // No emitted block light.
        VarInt(0).encode(&mut *out)?; // No empty sky sections.
        mask.as_slice().encode(&mut *out)?;
        VarInt((SECTIONS + 2) as i32).encode(&mut *out)?;
        for _ in 0..SECTIONS + 2 {
            LIGHT_SIZE.encode(&mut *out)?;
        }
        VarInt(0).encode(out)
    })
}

pub(super) fn changes(packet: ChunkDeltaUpdateS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    write(encoder, play_out::SECTION_BLOCKS_UPDATE, |out| {
        packet.chunk_sect_pos.encode(&mut *out)?;
        VarInt(packet.blocks.len() as i32).encode(&mut *out)?;
        for block in packet.blocks.iter() {
            let local = (u64::from(block.off_x()) << 8)
                | (u64::from(block.off_z()) << 4)
                | u64::from(block.off_y());
            let id = raw_state(u64::from(block.block_state()));
            VarLong(((u64::from(id) << 12) | local) as i64).encode(&mut *out)?;
        }
        Ok(())
    })
}
