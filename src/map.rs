//! A map as plain data: what a match needs to know, and its blocks.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

use valence::layer::chunk::Chunk;
use valence::nbt::Compound;
use valence::prelude::*;

use crate::arena::{Mode, TeamColor};
use crate::maps::places::Places;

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
#[derive(Clone, Default, PartialEq)]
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

    /// Every block that is not air.
    pub fn iter(&self) -> impl Iterator<Item = (BlockPos, BlockState)> + '_ {
        self.sections.iter().flat_map(|(&[x, y, z], blocks)| {
            let cells = blocks.iter().enumerate();
            cells
                .filter(|(_, state)| !state.is_air())
                .map(move |(index, &state)| {
                    let index = index as i32;
                    let pos = BlockPos::new(
                        x * 16 + (index & 15),
                        y * 16 + (index >> 8),
                        z * 16 + (index >> 4 & 15),
                    );
                    (pos, state)
                })
        })
    }
}

/// The data that some blocks carry, such as the face of a head.
pub type BlockEntities = HashMap<BlockPos, Compound>;

/// A chunk and where it is.
type Placed = ([i32; 2], UnloadedChunk);

/// The chunks of a world, made ready once and then copied for each one.
#[derive(Clone, Default)]
pub struct Chunks(OnceLock<Arc<Vec<Placed>>>);

impl Chunks {
    /// A new world with these blocks in it. It has one empty chunk around
    /// everything that is in `blocks` or in `include`. Clients draw a chunk only
    /// once they have all eight chunks around it, and from 1.18 on they do not
    /// draw players in other chunks either.
    pub fn layer(
        &self,
        blocks: &Blocks,
        entities: &BlockEntities,
        include: impl Iterator<Item = [i32; 2]>,
        dimensions: &DimensionTypeRegistry,
        biomes: &BiomeRegistry,
        server: &Server,
    ) -> LayerBundle {
        let mut layer = LayerBundle::new(ident!("overworld"), dimensions, biomes, server);
        let (min_y, height) = (layer.chunk.min_y(), layer.chunk.height());
        let prepared = self.0.get_or_init(|| {
            let (min, max) = blocks.chunk_bounds(include);
            let mut chunks = Vec::new();
            for cx in min[0]..=max[0] {
                for cz in min[1]..=max[1] {
                    let chunk = blocks.chunk([cx, cz], min_y, height, entities);
                    chunks.push(([cx, cz], chunk));
                }
            }
            Arc::new(chunks)
        });
        for (pos, chunk) in prepared.iter() {
            layer.chunk.insert_chunk(*pos, chunk.clone());
        }
        layer
    }
}

impl Blocks {
    /// The first and last chunk of a world with these blocks and places, with
    /// the empty chunk around them.
    pub fn chunk_bounds(&self, include: impl Iterator<Item = [i32; 2]>) -> ([i32; 2], [i32; 2]) {
        let mut min = [i32::MAX; 2];
        let mut max = [i32::MIN; 2];
        for [x, z] in self.sections.keys().map(|&[x, _, z]| [x, z]).chain(include) {
            min = [min[0].min(x), min[1].min(z)];
            max = [max[0].max(x), max[1].max(z)];
        }
        if min[0] > max[0] {
            (min, max) = ([0; 2], [0; 2]);
        }
        ([min[0] - 1, min[1] - 1], [max[0] + 1, max[1] + 1])
    }

    fn chunk(
        &self,
        [cx, cz]: [i32; 2],
        min_y: i32,
        height: u32,
        entities: &BlockEntities,
    ) -> UnloadedChunk {
        let mut chunk = UnloadedChunk::with_height(height);
        for y in (min_y >> 4)..(min_y + height as i32) >> 4 {
            let Some(blocks) = self.sections.get(&[cx, y, cz]) else {
                continue;
            };
            let base = y * 16 - min_y;
            for (index, &state) in blocks.iter().enumerate() {
                if state == BlockState::AIR {
                    continue;
                }
                let index = index as i32;
                let (x, up, z) = (index & 15, index >> 8, index >> 4 & 15);
                let (x, z, level) = (x as u32, z as u32, (base + up) as u32);
                // This adds the block entity that beds need.
                chunk.set_block(x, level, z, state);
                if state.block_entity_kind().is_some() {
                    let pos = BlockPos::new(cx * 16 + x as i32, y * 16 + up, cz * 16 + z as i32);
                    if let Some(data) = entities.get(&pos) {
                        chunk.set_block_entity(x, level, z, Some(data.clone()));
                    }
                }
            }
        }
        chunk
    }
}

/// The chunk that a position is in.
pub fn chunk_of([x, _, z]: [f64; 3]) -> [i32; 2] {
    [(x.floor() as i32) >> 4, (z.floor() as i32) >> 4]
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
    /// Where the team's iron and gold appear.
    pub forge: BlockPos,
    /// Forges beyond the first.
    pub extra_forges: Vec<BlockPos>,
    /// Where the keepers look.
    pub shop_yaw: f32,
    pub upgrades_yaw: f32,
    /// Shared by the team.
    pub team_chest: BlockPos,
    pub ender_chest: BlockPos,
}

impl Base {
    pub fn name(&self) -> &'static str {
        self.color.name()
    }

    pub fn wool(&self) -> (ItemKind, BlockState) {
        self.color.wool()
    }

    pub fn forges(&self) -> impl Iterator<Item = BlockPos> + '_ {
        std::iter::once(self.forge).chain(self.extra_forges.iter().copied())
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

/// A place that must stay free, and how far around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    pub at: BlockPos,
    pub radius: i32,
}

/// Whether two places are this close: in a circle, and as far up and down.
fn within(a: BlockPos, b: BlockPos, radius: i32) -> bool {
    let (x, y, z) = (a.x - b.x, a.y - b.y, a.z - b.z);
    y.abs() <= radius && x.abs().max(z.abs()) <= radius && x * x + z * z <= radius * radius
}

#[derive(Clone)]
pub struct Map {
    /// The name of its folder, which settings and commands use.
    pub name: String,
    /// The name that players see.
    pub title: String,
    /// Who made it, as players see it. May be empty.
    pub author: String,
    pub modes: Vec<Mode>,
    pub bases: Vec<Base>,
    pub generators: Vec<GeneratorSite>,
    /// Where queued players wait, and the blocks that go away at the start.
    pub waiting_spawn: [f64; 3],
    pub waiting_area: Region,
    pub spectator_spawn: [f64; 3],
    /// Players cannot place blocks outside this box.
    pub build: Region,
    /// Below this height a player dies.
    pub void_height: f64,
    /// The places around which no block may be put.
    pub zones: Vec<Zone>,
    /// How far around a bed is open all the same, so that it can be covered.
    pub bed_free: i32,
    /// What its `map.toml` says about its generators, over `gameplay.toml`.
    pub rates: toml::Table,
    /// What its `places.toml` puts there, besides the signs.
    pub places: Places,
    pub blocks: Blocks,
    pub block_entities: BlockEntities,
    pub chunks: Chunks,
}

impl Map {
    /// Whether nothing may be put here.
    pub fn is_protected(&self, pos: BlockPos) -> bool {
        // Where someone or something is, also beside a bed.
        let taken = |zone: &Zone| zone.at == pos || zone.at.get_in_direction(Direction::Up) == pos;
        if !self.build.contains(pos) || self.zones.iter().any(taken) {
            return true;
        }
        let mut beds = self.bases.iter().flat_map(Base::bed_blocks);
        self.zones
            .iter()
            .any(|zone| within(zone.at, pos, zone.radius))
            && !beds.any(|bed| within(bed, pos, self.bed_free))
    }

    /// The chunks that a match needs besides those with blocks: the build box
    /// and every place where players are put.
    fn reached(&self) -> impl Iterator<Item = [i32; 2]> + '_ {
        let low = [self.build.min.x >> 4, self.build.min.z >> 4];
        let high = [self.build.max.x >> 4, self.build.max.z >> 4];
        let spawns = self.bases.iter().map(|base| base.spawn);
        let places = spawns.chain([self.waiting_spawn, self.spectator_spawn]);
        [low, high].into_iter().chain(places.map(chunk_of))
    }

    /// The first and last chunk of a match's world.
    pub fn chunk_bounds(&self) -> ([i32; 2], [i32; 2]) {
        self.blocks.chunk_bounds(self.reached())
    }

    /// A new world with this map in it.
    pub fn layer(
        &self,
        dimensions: &DimensionTypeRegistry,
        biomes: &BiomeRegistry,
        server: &Server,
    ) -> LayerBundle {
        let (entities, reached) = (&self.block_entities, self.reached());
        self.chunks
            .layer(&self.blocks, entities, reached, dimensions, biomes, server)
    }
}
