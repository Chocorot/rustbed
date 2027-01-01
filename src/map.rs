//! A map as plain data: what a match needs to know, and its blocks.

use valence::prelude::*;

pub use rustgate_sdk::worlds::{chunk_of, BlockEntities, Blocks, Chunks, Region};

use crate::arena::{Mode, TeamColor};
use crate::maps::places::Places;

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
