//! The lobby: a map with markers of its own.

use valence::prelude::*;

use super::check::{at, Findings};
use super::markers::{Kind, Marker};
use super::source::Source;
use crate::arena::{self, Mode};
use crate::map::{chunk_of, BlockEntities, Blocks, Chunks};

/// The world that players arrive in and return to.
#[derive(Resource, Clone)]
pub struct Lobby {
    pub spawn: [f64; 3],
    pub yaw: f32,
    /// Below this height a player is put back.
    pub void_height: f64,
    /// A guide for each mode: where it stands and where it looks.
    pub guides: Vec<(Mode, BlockPos, f32)>,
    /// Where a player's own numbers can be shown.
    #[allow(dead_code)] // For the statistics.
    pub stats: Vec<BlockPos>,
    /// Where leaderboards can be shown.
    #[allow(dead_code)] // For the statistics.
    pub boards: Vec<BlockPos>,
    pub blocks: Blocks,
    pub block_entities: BlockEntities,
    pub chunks: Chunks,
}

impl Lobby {
    pub fn layer(
        &self,
        dimensions: &DimensionTypeRegistry,
        biomes: &BiomeRegistry,
        server: &Server,
    ) -> LayerBundle {
        let spawn = std::iter::once(chunk_of(self.spawn));
        let entities = &self.block_entities;
        self.chunks
            .layer(&self.blocks, entities, spawn, dimensions, biomes, server)
    }
}

/// Makes a lobby of a world whose markers include `[lobby]`.
pub fn build(source: Source, markers: &[Marker], findings: &mut Findings) -> Option<Lobby> {
    let of = |kind| markers.iter().filter(move |marker| marker.kind == kind);
    let Some(start) = of(Kind::Lobby).next() else {
        findings.error("no [lobby] sign, which marks where players arrive");
        return None;
    };
    if of(Kind::Lobby).count() > 1 {
        findings.warn("more than one [lobby] sign: the first is used");
    }
    let mut guides = Vec::new();
    for marker in of(Kind::Play) {
        match super::meta::mode(&marker.detail) {
            Some(mode) => guides.push((mode, marker.pos, marker.yaw)),
            None => findings.warn(format!(
                "[play] at {} names no mode: write solo, doubles, 3v3v3v3, 4v4v4v4 or 4v4",
                at(marker.pos)
            )),
        }
    }
    for mode in Mode::ALL {
        if guides.iter().all(|(found, _, _)| *found != mode) {
            findings.warn(format!("no [play] sign for {}", mode.name()));
        }
    }
    findings.stands(&source.blocks, start.pos, "the [lobby] sign", true);
    for &(mode, pos, _) in &guides {
        let what = format!("the [play] sign for {}", mode.name());
        findings.stands(&source.blocks, pos, &what, false);
    }
    let spawn = <[f64; 3]>::from(arena::feet(start.pos));
    Some(Lobby {
        spawn,
        yaw: start.yaw,
        void_height: spawn[1] - 20.0,
        guides,
        stats: of(Kind::Stats).map(|marker| marker.pos).collect(),
        boards: of(Kind::Board).map(|marker| marker.pos).collect(),
        blocks: source.blocks,
        block_entities: source.entities,
        chunks: Chunks::default(),
    })
}
