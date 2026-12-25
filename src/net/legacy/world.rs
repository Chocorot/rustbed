use anyhow::Result;
use valence::prelude::*;
use valence::protocol::packets::play::{ChunkDataS2c, ChunkDeltaUpdateS2c};
use valence::protocol::{Decode, Encode, PacketEncoder, VarInt};

use super::super::{
    palette::Palette,
    versions::{block_entities, OLDEST, V1_8},
    write,
};

const SECTION_BLOCKS: usize = 4096;
const LIGHT_BYTES: usize = 2048;
const LEGACY_SECTIONS: usize = 16;
const MODERN_OVERWORLD_MIN_SECTION: i32 = -4;

pub(in crate::net) fn block_position(pos: BlockPos, out: &mut Vec<u8>) -> Result<()> {
    let x = u64::from(pos.x as u32 & 0x3ff_ffff);
    let y = u64::from(pos.y as u32 & 0xfff);
    let z = u64::from(pos.z as u32 & 0x3ff_ffff);
    (x << 38 | y << 26 | z).encode(out)
}

pub(in crate::net) fn read_position(body: &mut &[u8]) -> Result<BlockPos> {
    let pos = i64::decode(body)?;
    Ok(BlockPos::new(
        (pos >> 38) as i32,
        ((pos >> 26) & 0xfff) as i32,
        ((pos << 38) >> 38) as i32,
    ))
}

/// The block ID times 16 plus its data value.
pub(in crate::net) fn state(block: BlockState) -> u16 {
    OLDEST.state(block) as u16
}

fn raw_state(raw: u64) -> u16 {
    u16::try_from(raw)
        .ok()
        .and_then(BlockState::from_raw)
        .map_or(16, state)
}

pub(super) fn chunk(packet: ChunkDataS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    let mut body = packet.blocks_and_biomes;
    let mut buffer = Vec::new();
    let mut mask = 0u16;
    let mut section = MODERN_OVERWORLD_MIN_SECTION;
    let mut palettes = Vec::new();
    while !body.is_empty() {
        let count = u16::decode(&mut body)?;
        let blocks = Palette::read(&mut body, 8, SECTION_BLOCKS)?;
        Palette::read(&mut body, 3, 64)?;
        if count > 0 && (0..LEGACY_SECTIONS as i32).contains(&section) {
            mask |= 1 << section;
            if blocks.bits == 0 {
                let block = raw_state(blocks.at(0)?).to_le_bytes();
                for _ in 0..SECTION_BLOCKS {
                    buffer.extend_from_slice(&block);
                }
            } else {
                for index in 0..SECTION_BLOCKS {
                    buffer.extend_from_slice(&raw_state(blocks.at(index)?).to_le_bytes());
                }
            }
        }
        section += 1;
        palettes.push(blocks);
    }

    // A zero section mask with ground-up set is treated as a chunk unload in 1.8.
    if mask == 0 {
        mask = 1;
        buffer.resize(SECTION_BLOCKS * 2, 0);
    }
    let sections = mask.count_ones() as usize;
    buffer.resize(buffer.len() + LIGHT_BYTES * sections, 0);
    buffer.resize(buffer.len() + LIGHT_BYTES * sections, 0xff);
    buffer.resize(buffer.len() + 256, 1);
    write(encoder, 0x21, |out| {
        packet.pos.x.encode(&mut *out)?;
        packet.pos.z.encode(&mut *out)?;
        true.encode(&mut *out)?;
        mask.encode(&mut *out)?;
        buffer.as_slice().encode(out)
    })?;
    let states: Vec<_> = palettes.iter().collect();
    for found in block_entities::find(&packet, &states)? {
        if (0..256).contains(&found.position.y) {
            block_entities::send_old(V1_8, &found, encoder)?;
        }
    }
    Ok(())
}

pub(super) fn unload(x: i32, z: i32, encoder: &mut PacketEncoder) -> Result<()> {
    write(encoder, 0x21, |out| {
        x.encode(&mut *out)?;
        z.encode(&mut *out)?;
        true.encode(&mut *out)?;
        0u16.encode(&mut *out)?;
        VarInt(0).encode(out)
    })
}

pub(super) fn change(pos: BlockPos, block: BlockState, encoder: &mut PacketEncoder) -> Result<()> {
    if !(0..256).contains(&pos.y) {
        return Ok(());
    }
    write(encoder, 0x23, |out| {
        block_position(pos, out)?;
        VarInt(i32::from(state(block))).encode(out)
    })
}

pub(super) fn changes(packet: ChunkDeltaUpdateS2c<'_>, encoder: &mut PacketEncoder) -> Result<()> {
    let section_y = packet.chunk_sect_pos.y * 16;
    if !(0..256).contains(&section_y) {
        return Ok(());
    }
    write(encoder, 0x22, |out| {
        packet.chunk_sect_pos.x.encode(&mut *out)?;
        packet.chunk_sect_pos.z.encode(&mut *out)?;
        VarInt(packet.blocks.len() as i32).encode(&mut *out)?;
        for block in packet.blocks.iter() {
            (block.off_x() << 4 | block.off_z()).encode(&mut *out)?;
            (section_y as u8 + block.off_y()).encode(&mut *out)?;
            VarInt(i32::from(raw_state(u64::from(block.block_state())))).encode(&mut *out)?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_both_halves_of_a_north_facing_bed() {
        let foot = BlockState::RED_BED
            .set(PropName::Facing, PropValue::North)
            .set(PropName::Part, PropValue::Foot);
        let head = foot.set(PropName::Part, PropValue::Head);
        assert_eq!(state(foot), 26 * 16 + 2);
        assert_eq!(state(head), 26 * 16 + 10);
    }

    #[test]
    fn preserves_negative_legacy_block_coordinates() {
        let pos = BlockPos::new(-41, 65, -57);
        let mut encoded = Vec::new();
        block_position(pos, &mut encoded).unwrap();
        assert_eq!(read_position(&mut encoded.as_slice()).unwrap(), pos);
    }
}
