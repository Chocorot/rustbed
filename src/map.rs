//! A map as plain data: what a match needs to know, and its blocks.

use std::collections::{BTreeMap, HashSet};

use valence::layer::chunk::Chunk;
use valence::prelude::*;

use crate::arena::{Mode, TeamColor};

/// A box of blocks, including both corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub min: BlockPos,
    pub max: BlockPos,
}

impl Region {
    pub fn contains(&self, pos: BlockPos) -> bool {
        (self.min.x..=self.max.x).contains(&pos.x)
            && (self.min.y..=self.max.y).contains(&pos.y)
            && (self.min.z..=self.max.z).contains(&pos.z)
    }

    pub fn positions(self) -> impl Iterator<Item = BlockPos> {
        (self.min.x..=self.max.x).flat_map(move |x| {
            (self.min.y..=self.max.y)
                .flat_map(move |y| (self.min.z..=self.max.z).map(move |z| BlockPos::new(x, y, z)))
        })
    }
}

/// The blocks of a map, in sections of 16 blocks a side. Air takes no room.
#[derive(Clone, Default)]
pub struct Blocks {
    sections: BTreeMap<[i32; 3], Box<[BlockState; 4096]>>,
}

impl Blocks {
    fn split(pos: BlockPos) -> ([i32; 3], usize) {
        let section = [pos.x >> 4, pos.y >> 4, pos.z >> 4];
        let index = (pos.y & 15) << 8 | (pos.z & 15) << 4 | (pos.x & 15);
        (section, index as usize)
    }

    pub fn set(&mut self, pos: impl Into<BlockPos>, state: BlockState) {
        let (section, index) = Self::split(pos.into());
        let blocks = self
            .sections
            .entry(section)
            .or_insert_with(|| Box::new([BlockState::AIR; 4096]));
        blocks[index] = state;
    }

    pub fn get(&self, pos: BlockPos) -> BlockState {
        let (section, index) = Self::split(pos);
        self.sections
            .get(&section)
            .map_or(BlockState::AIR, |blocks| blocks[index])
    }
}

/// Where a team's bed stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bed {
    pub foot: BlockPos,
    pub head: BlockPos,
    pub facing: PropValue,
}

/// A team's island. The place of a base in `Map::bases` is the team's number.
#[derive(Clone, Debug)]
pub struct Base {
    pub index: usize,
    pub color: TeamColor,
    pub spawn: [f64; 3],
    pub yaw: f32,
    pub bed: Bed,
    pub shop: BlockPos,
    pub upgrades: BlockPos,
    pub forge: BlockPos,
    /// Shared by the team.
    #[allow(dead_code)] // For the chests.
    pub team_chest: BlockPos,
    #[allow(dead_code)] // For the chests.
    pub ender_chest: BlockPos,
}

impl Base {
    pub fn name(&self) -> &'static str {
        self.color.name()
    }

    pub fn wool(&self) -> (ItemKind, BlockState) {
        self.color.wool()
    }

    pub fn bed_blocks(&self) -> [BlockPos; 2] {
        [self.bed.foot, self.bed.head]
    }

    /// The shop keeper, or the one for upgrades.
    pub fn keeper(&self, upgrades: bool) -> BlockPos {
        if upgrades {
            self.upgrades
        } else {
            self.shop
        }
    }
}

/// A diamond or emerald generator. The iron and gold of a base are at its forge.
#[derive(Clone, Copy, Debug)]
pub struct GeneratorSite {
    pub pos: BlockPos,
    pub item: ItemKind,
}

#[derive(Clone)]
pub struct Map {
    pub name: String,
    pub modes: Vec<Mode>,
    pub bases: Vec<Base>,
    pub generators: Vec<GeneratorSite>,
    /// Where queued players wait, and the blocks that go away at the start.
    pub waiting_spawn: [f64; 3],
    pub waiting_area: Region,
    #[allow(dead_code)] // For spectators.
    pub spectator_spawn: [f64; 3],
    /// Players cannot place blocks outside this box.
    pub build: Region,
    /// Below this height a player dies.
    pub void_height: f64,
    /// Places where no block may be put.
    pub protected: HashSet<BlockPos>,
    pub blocks: Blocks,
}

impl Map {
    /// The first and last chunk that a match needs. Clients draw a chunk only
    /// once they have all eight chunks around it, and from 1.18 on they do not
    /// draw players in other chunks either. So there is an empty chunk around
    /// everything that players can reach and see.
    pub fn chunk_bounds(&self) -> ([i32; 2], [i32; 2]) {
        let mut min = [self.build.min.x >> 4, self.build.min.z >> 4];
        let mut max = [self.build.max.x >> 4, self.build.max.z >> 4];
        let mut include = |x: i32, z: i32| {
            min = [min[0].min(x), min[1].min(z)];
            max = [max[0].max(x), max[1].max(z)];
        };
        for &[x, _, z] in self.blocks.sections.keys() {
            include(x, z);
        }
        let spawns = self.bases.iter().map(|base| base.spawn);
        for [x, _, z] in spawns.chain([self.waiting_spawn, self.spectator_spawn]) {
            include((x.floor() as i32) >> 4, (z.floor() as i32) >> 4);
        }
        ([min[0] - 1, min[1] - 1], [max[0] + 1, max[1] + 1])
    }

    /// A new world with this map in it.
    pub fn layer(
        &self,
        dimensions: &DimensionTypeRegistry,
        biomes: &BiomeRegistry,
        server: &Server,
    ) -> LayerBundle {
        let mut layer = LayerBundle::new(ident!("overworld"), dimensions, biomes, server);
        let (min_y, height) = (layer.chunk.min_y(), layer.chunk.height());
        let (min, max) = self.chunk_bounds();
        for cx in min[0]..=max[0] {
            for cz in min[1]..=max[1] {
                let mut chunk = UnloadedChunk::with_height(height);
                for y in (min_y >> 4)..(min_y + height as i32) >> 4 {
                    let Some(blocks) = self.blocks.sections.get(&[cx, y, cz]) else {
                        continue;
                    };
                    let base = (y * 16 - min_y) as u32;
                    for (index, &state) in blocks.iter().enumerate() {
                        if state != BlockState::AIR {
                            let index = index as u32;
                            let (x, y, z) = (index & 15, base + (index >> 8), index >> 4 & 15);
                            // This adds the block entity that beds need.
                            chunk.set_block(x, y, z, state);
                        }
                    }
                }
                layer.chunk.insert_chunk([cx, cz], chunk);
            }
        }
        layer
    }
}
