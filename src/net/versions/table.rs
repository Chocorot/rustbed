use std::io::Read;
use std::sync::OnceLock;

use anyhow::{ensure, Result};
use valence::prelude::*;
use valence::protocol::{Encode, PacketEncoder};

use super::super::{legacy, write};
use super::tables::{In, Out, IN, TABLES};
use super::text;

/// What one Minecraft release numbers differently from the others. The
/// generator in `tools` fills these in, and -1 marks something a release lacks.
pub struct Table {
    pub protocol: i32,
    pub releases: &'static [&'static str],
    pub clientbound: &'static [i32],
    pub serverbound: &'static [i32],
    /// Every block state and item of 1.20.1, as this release numbers them.
    pub ids: Ids,
    /// The entity kinds in the order of `entities::KINDS`. Empty before 1.13.
    pub entities: &'static [i32],
    /// Particle IDs by the 1.20.1 ID.
    pub particles: &'static [i32],
    /// Item component IDs from 1.20.5 on.
    pub components: &'static [i32],
    /// Attack speed, movement speed, and max health from 1.20.5 on.
    pub attributes: &'static [i32],
    /// Enchantment IDs by the 1.20.1 ID, for 1.20.5 alone. Later releases only
    /// know the enchantments in a registry that Rustbed does not send.
    pub enchantments: &'static [i32],
    pub string_parser: i32,
    pub bed_entity: i32,
    pub plains: i32,
    pub player_attack: i32,
    pub overworld_clock: i32,
    pub registries: &'static [u8],
    pub tags: &'static [u8],
}

/// The numbers of one release for the things of 1.20.1, unpacked on first use.
pub struct Ids {
    packed: &'static [u8],
    lists: OnceLock<Lists>,
}

pub struct Lists {
    /// By block state. Before 1.13 the block ID times 16 plus its data.
    pub states: Vec<i32>,
    /// By item. Before 1.13 the item ID times 65536 plus its damage.
    pub items: Vec<i32>,
    /// By block, for block registry IDs. Empty for 1.8.
    pub blocks: Vec<i32>,
}

impl Ids {
    pub const fn new(packed: &'static [u8]) -> Self {
        Self {
            packed,
            lists: OnceLock::new(),
        }
    }

    pub fn get(&self) -> &Lists {
        self.lists
            .get_or_init(|| unpack(self.packed).expect("the generator wrote a readable ID file"))
    }
}

/// Three lists, each a length followed by the differences between neighbors.
fn unpack(packed: &[u8]) -> Result<Lists> {
    let mut data = Vec::new();
    flate2::read::ZlibDecoder::new(packed).read_to_end(&mut data)?;
    let mut words = data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| i32::from_le_bytes(*word));
    let mut list = || {
        let length = words.next().unwrap_or(0);
        let mut last = 0i32;
        (0..length)
            .filter_map(|_| {
                last = last.wrapping_add(words.next()?);
                Some(last)
            })
            .collect()
    };
    Ok(Lists {
        states: list(),
        items: list(),
        blocks: list(),
    })
}

pub const V1_8: i32 = 47;

/// 1.8 shares the translation of most packets. It has no generated table: its
/// packets are numbered here, and it is not one of `Table::all`.
pub static OLDEST: Table = Table {
    protocol: V1_8,
    releases: &["1.8", "1.8.9"],
    clientbound: &old_packets(),
    serverbound: &[],
    ids: Ids::new(include_bytes!("data/v1_8.ids")),
    entities: &[],
    particles: &[],
    components: &[],
    attributes: &[],
    enchantments: &[],
    string_parser: -1,
    bed_entity: -1,
    plains: 1,
    player_attack: -1,
    overworld_clock: -1,
    registries: &[],
    tags: &[],
};

const fn old_packets() -> [i32; 128] {
    let mut ids = [-1; 128];
    macro_rules! set {
        ($($packet:ident $id:literal)*) => { $(ids[Out::$packet as usize] = $id;)* };
    }
    set!(
        KeepAlive 0x00 Login 0x01 Chat 0x02 Time 0x03 Equipment 0x04 SpawnPosition 0x05
        Health 0x06 Respawn 0x07 Position 0x08 HeldSlot 0x09 Animation 0x0b Collect 0x0d
        SpawnPlayer 0x0c SpawnEntity 0x0e SpawnMob 0x0f Velocity 0x12 Destroy 0x13
        Move 0x15 Look 0x16 MoveLook 0x17 Teleport 0x18 HeadYaw 0x19 Status 0x1a
        Passengers 0x1b Metadata 0x1c Effect 0x1d RemoveEffect 0x1e Experience 0x1f
        Attributes 0x20 Chunk 0x21 Blocks 0x22 Block 0x23 BlockEvent 0x24 BlockBreak 0x25
        WorldEvent 0x28 Sound 0x29 Particle 0x2a GameEvent 0x2b SpawnGlobal 0x2c
        OpenWindow 0x2d CloseWindow 0x2e SetSlot 0x2f WindowItems 0x30 Transaction 0x32
        PlayerInfo 0x38 Abilities 0x39 Suggestions 0x3a Objective 0x3b Score 0x3c
        DisplayObjective 0x3d Team 0x3e Disconnect 0x40 Camera 0x43 OldTitle 0x45
        ListHeader 0x47 Payload 0x3f
    );
    ids
}

/// Releases that passed a full match. The others only work on a development
/// server until they do.
const VERIFIED: &[i32] = &[
    107, 108, 109, 110, 210, 315, 316, 335, 338, 340, 393, 401, 404, 477, 480, 485, 490, 498, 573,
    575, 578, 735, 736, 751, 753, 754, 755, 756, 757, 758, 759, 760, 761, 762, 764, 765, 766, 767,
    768, 769, 770, 771, 772, 773, 774, 775, 776, 777, 778, 779,
];

// Releases in which a packet format used by Rustbed changed.
pub const V1_9: i32 = 107;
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
pub const V1_21: i32 = 767;
pub const V1_21_2: i32 = 768;
pub const V1_21_4: i32 = 769;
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
        Self::all().iter().find(|table| table.protocol == protocol)
    }

    pub fn all() -> &'static [Self] {
        &TABLES
    }

    pub fn verified(&self) -> bool {
        VERIFIED.contains(&self.protocol)
    }

    pub fn newest() -> &'static Self {
        Self::all()
            .last()
            .expect("the version tables are never empty")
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

    /// How to learn that a client before 1.14 has done a tick: the packet that
    /// refuses a click, the client's answer to it, and its moves: on the ground,
    /// position, look, and the last two together.
    pub fn ticks(&self) -> Option<(i32, i32, [i32; 3], i32)> {
        let id = |packet: In| self.serverbound[packet as usize];
        let question = self.clientbound(Out::Transaction).ok()?;
        // The answer comes two places before a click in all of these releases.
        (self.protocol < V1_14).then(|| {
            let moves = [In::Ground, In::Position, In::Look].map(id);
            (question, id(In::Click) - 2, moves, id(In::PositionLook))
        })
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

    /// Writes a text component with its colors, as this release reads them.
    pub fn text(&self, value: &Text, out: &mut Vec<u8>) -> Result<()> {
        text::write(self.protocol, value, out)
    }

    /// The release's number for an item.
    pub fn item(&self, kind: ItemKind) -> i32 {
        let items = &self.ids.get().items;
        items.get(usize::from(kind.to_raw())).copied().unwrap_or(0)
    }

    /// The release's number for a block state.
    pub fn state(&self, block: BlockState) -> i32 {
        let states = &self.ids.get().states;
        states
            .get(usize::from(block.to_raw()))
            .copied()
            .unwrap_or(0)
    }

    /// The release's particle for a 1.20.1 particle ID.
    pub fn particle(&self, id: usize) -> Option<i32> {
        // 1.8 numbers particles like 1.9, but stops at the barrier.
        let particle = if self.protocol == V1_8 {
            TABLES[0].particles.get(id).filter(|id| **id <= 41)
        } else {
            self.particles.get(id)
        };
        particle.copied().filter(|id| *id >= 0)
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
