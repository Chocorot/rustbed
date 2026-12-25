use anyhow::{ensure, Result};
use valence::prelude::*;
use valence::protocol::{Encode, PacketEncoder};

use super::super::{legacy, write};
use super::tables::{In, Out, IN, TABLES};

/// What one Minecraft release numbers differently from the others. The
/// generator in `tools` fills these in, and -1 marks something a release lacks.
pub struct Table {
    pub protocol: i32,
    pub releases: &'static [&'static str],
    pub clientbound: &'static [i32],
    pub serverbound: &'static [i32],
    /// Block state IDs in the order of `BLOCKS`. Empty before 1.13.
    pub states: &'static [i32],
    /// Bed head and foot states facing north, south, west, and east.
    pub beds: &'static [i32],
    /// Block registry IDs in the order of `BLOCKS`. Empty before 1.13.
    pub blocks: &'static [i32],
    /// Item IDs in the order of `ITEMS`. Empty before 1.13.
    pub items: &'static [i32],
    /// Player, villager, and item. Empty before 1.13.
    pub entities: &'static [i32],
    pub custom_name: i32,
    pub lore: i32,
    pub attack_speed: i32,
    pub string_parser: i32,
    pub bed_entity: i32,
    pub plains: i32,
    pub player_attack: i32,
    pub registries: &'static [u8],
    pub tags: &'static [u8],
}

/// Releases that passed a full match. The others only work on a development
/// server until they do.
const VERIFIED: &[i32] = &[
    107, 108, 109, 110, 210, 315, 316, 335, 338, 340, 393, 401, 404, 477, 480, 485, 490, 498, 573,
    575, 578, 735, 736, 751, 753, 754, 755, 756, 757, 758, 759, 760, 761, 762, 764, 765, 766, 767,
    768, 769, 770, 771, 772, 773, 774, 775, 776, 777, 778, 779,
];

// Releases in which a packet format used by Skyforge changed.
pub const V1_9_1: i32 = 108;
pub const V1_9_3: i32 = 110;
pub const V1_10: i32 = 210;
pub const V1_11: i32 = 315;
pub const V1_12: i32 = 335;
pub const V1_12_2: i32 = 340;
pub const V1_13: i32 = 393;
pub const V1_13_2: i32 = 404;
pub const V1_14: i32 = 477;
pub const V1_15: i32 = 573;
pub const V1_16: i32 = 735;
pub const V1_16_2: i32 = 751;
pub const V1_17: i32 = 755;
pub const V1_17_1: i32 = 756;
pub const V1_18: i32 = 757;
pub const V1_18_2: i32 = 758;
pub const V1_19: i32 = 759;
pub const V1_19_1: i32 = 760;
pub const V1_19_3: i32 = 761;
pub const V1_19_4: i32 = 762;
pub const V1_20: i32 = 763;
pub const V1_20_2: i32 = 764;
pub const V1_20_3: i32 = 765;
pub const V1_20_5: i32 = 766;
pub const V1_21_2: i32 = 768;
pub const V1_21_5: i32 = 770;
pub const V1_21_6: i32 = 771;
pub const V1_21_9: i32 = 773;
pub const V1_21_11: i32 = 774;
pub const V26_1: i32 = 775;
pub const V26_2: i32 = 776;
pub const V26_3: i32 = 777;
pub const V26_4: i32 = 778;

impl Table {
    pub fn find(protocol: i32) -> Option<&'static Self> {
        TABLES.iter().find(|table| table.protocol == protocol)
    }

    pub fn all() -> &'static [Self] {
        TABLES
    }

    pub fn verified(&self) -> bool {
        VERIFIED.contains(&self.protocol)
    }

    pub fn newest() -> &'static Self {
        TABLES.last().expect("the version tables are never empty")
    }

    pub fn clientbound(&self, packet: Out) -> Result<i32> {
        let id = self.clientbound[packet as usize];
        ensure!(id >= 0, "protocol {} has no {packet:?}", self.protocol);
        Ok(id)
    }

    pub fn serverbound(&self, id: i32) -> Option<In> {
        // A packet that this release does not have is listed as -1.
        let index = self
            .serverbound
            .iter()
            .position(|known| *known == id && id >= 0)?;
        IN.get(index)
            .copied()
            .filter(|packet| !packet.configuration())
    }

    pub fn configuration(&self, id: i32) -> Option<In> {
        IN.iter().copied().find(|packet| {
            id >= 0 && packet.configuration() && self.serverbound[*packet as usize] == id
        })
    }

    pub fn write(
        &self,
        encoder: &mut PacketEncoder,
        packet: Out,
        body: impl FnOnce(&mut Vec<u8>) -> Result<()>,
    ) -> Result<()> {
        write(encoder, self.clientbound(packet)?, body)
    }

    /// Text is JSON until 1.20.2 and binary NBT afterwards.
    pub fn text(&self, value: &Text, out: &mut Vec<u8>) -> Result<()> {
        if self.protocol < V1_20_3 {
            return value.encode(out);
        }
        let literal = value.to_legacy_lossy();
        let bytes = literal.as_bytes();
        ensure!(
            bytes.len() <= u16::MAX.into(),
            "text component exceeds wire size"
        );
        // A string is a valid unnamed-NBT Text component and suffices for Skyforge's labels.
        8u8.encode(&mut *out)?;
        (bytes.len() as u16).encode(&mut *out)?;
        out.extend_from_slice(bytes);
        Ok(())
    }

    pub fn position(&self, position: BlockPos, out: &mut Vec<u8>) -> Result<()> {
        if self.protocol < V1_14 {
            legacy::world::block_position(position, out)
        } else {
            position.encode(out)
        }
    }
}

impl In {
    fn configuration(self) -> bool {
        matches!(
            self,
            Self::ConfigSettings | Self::ConfigFinish | Self::ConfigPacks
        )
    }
}
