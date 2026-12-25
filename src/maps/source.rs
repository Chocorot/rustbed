//! What a reader takes from a world or a schematic, before the signs are read.

use std::collections::{BTreeMap, HashMap};

use anyhow::{ensure, Result};
use valence::nbt::Compound;
use valence::prelude::*;

use crate::map::Blocks;

/// The most blocks, other than air, that a map may have.
pub const MAX_BLOCKS: usize = 4_000_000;
/// The widest a map may be, in blocks, along x or z.
pub const MAX_WIDTH: i32 = 640;
const MAX_SIGNS: usize = 4096;

#[derive(Clone, Debug)]
pub struct Sign {
    pub pos: BlockPos,
    /// Where the writing looks: 0 is south, 90 west.
    pub yaw: f32,
    /// The front, without spaces around.
    pub lines: [String; 4],
}

#[derive(Default)]
pub struct Source {
    pub blocks: Blocks,
    pub signs: Vec<Sign>,
    /// The data of the blocks that carry some, by position.
    pub entities: HashMap<BlockPos, Compound>,
    /// Blocks that this server does not know, with what took their place and
    /// how many there were.
    pub replaced: BTreeMap<(String, &'static str), usize>,
    /// The data version of what is being read, which says how texts are stored.
    pub data_version: i64,
    /// Other things worth telling the map's maker.
    pub notes: Vec<String>,
    count: usize,
    bounds: Option<(BlockPos, BlockPos)>,
}

impl Source {
    /// Puts a block that is not air, and keeps the map within its limits.
    pub fn set(&mut self, pos: BlockPos, state: BlockState) -> Result<()> {
        self.count += 1;
        ensure!(
            self.count <= MAX_BLOCKS,
            "more than {MAX_BLOCKS} blocks: build the map in an empty (void) world"
        );
        let (min, max) = self.bounds.unwrap_or((pos, pos));
        let min = BlockPos::new(min.x.min(pos.x), min.y.min(pos.y), min.z.min(pos.z));
        let max = BlockPos::new(max.x.max(pos.x), max.y.max(pos.y), max.z.max(pos.z));
        ensure!(
            i64::from(max.x) - i64::from(min.x) < i64::from(MAX_WIDTH)
                && i64::from(max.z) - i64::from(min.z) < i64::from(MAX_WIDTH),
            "the blocks spread over more than {MAX_WIDTH} blocks \
             (from {min:?} to {max:?}): build the map in an empty (void) world, \
             near the middle"
        );
        self.bounds = Some((min, max));
        self.blocks.set(pos, state);
        Ok(())
    }

    pub fn sign(&mut self, sign: Sign) -> Result<()> {
        ensure!(self.signs.len() < MAX_SIGNS, "too many signs");
        self.signs.push(sign);
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}
