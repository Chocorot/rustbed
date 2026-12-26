//! The lobby: a map with markers of its own.

use valence::prelude::*;

use super::check::{at, Findings};
use super::markers::{Kind, Marker};
use super::places::{BoardPlace, NpcPlace, Places, Shows, Spot, LIFT};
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
    /// What stands in it.
    pub places: Places,
    pub blocks: Blocks,
    pub block_entities: BlockEntities,
    pub chunks: Chunks,
}

impl Lobby {
    /// Puts other things in it. Players arrive where these say.
    pub fn set_places(&mut self, places: Places) {
        if let Some(Spot { at, yaw }) = places.spawn {
            self.spawn = at.into();
            self.yaw = yaw;
            self.void_height = at.y - 20.0;
        }
        self.places = places;
    }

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

/// Makes a lobby of a world whose markers include `[lobby]`, or whose own file
/// says where players arrive. The file, if there is one, decides over the signs.
pub fn build(
    source: Source,
    markers: &[Marker],
    own: Option<Places>,
    findings: &mut Findings,
) -> Option<Lobby> {
    let of = |kind| markers.iter().filter(move |marker| marker.kind == kind);
    if of(Kind::Lobby).count() > 1 {
        findings.warn("more than one [lobby] sign: the first is used");
    }
    let sign = of(Kind::Lobby).next().map(|marker| Spot {
        at: arena::feet(marker.pos),
        yaw: marker.yaw,
    });
    let Some(spawn) = own.as_ref().and_then(|own| own.spawn).or(sign) else {
        findings.error("no [lobby] sign, which marks where players arrive");
        return None;
    };
    let mut places = own.unwrap_or_else(|| of_signs(markers, findings));
    places.spawn = Some(spawn);
    let start = BlockPos::from(spawn.at);
    findings.stands(
        &source.blocks,
        start,
        "the place where players arrive",
        true,
    );
    for npc in &places.npcs {
        let what = format!("the character {}", npc.id);
        findings.stands(&source.blocks, npc.spot.at.into(), &what, false);
    }
    let mut lobby = Lobby {
        spawn: spawn.at.into(),
        yaw: spawn.yaw,
        void_height: 0.0,
        places: Places::default(),
        blocks: source.blocks,
        block_entities: source.entities,
        chunks: Chunks::default(),
    };
    lobby.set_places(places);
    Some(lobby)
}

/// What the signs of a lobby stand for.
fn of_signs(markers: &[Marker], findings: &mut Findings) -> Places {
    let of = |kind| markers.iter().filter(move |marker| marker.kind == kind);
    let mut places = Places::default();
    for marker in of(Kind::Play) {
        let Some(mode) = Mode::find(&marker.detail) else {
            findings.warn(format!(
                "[play] at {} names no mode: write solo, doubles, 3v3v3v3, 4v4v4v4 or 4v4",
                at(marker.pos)
            ));
            continue;
        };
        let mut guide = NpcPlace::guide(mode, arena::feet(marker.pos), marker.yaw);
        let same = places
            .npcs
            .iter()
            .filter(|npc| npc.id.starts_with(&guide.id));
        let same = same.count();
        if same > 0 {
            guide.id = format!("{}-{}", guide.id, same + 1);
        }
        places.npcs.push(guide);
    }
    for mode in Mode::ALL {
        if places.npcs.iter().all(|npc| npc.id != mode.short()) {
            findings.warn(format!("no [play] sign for {}", mode.name()));
        }
    }
    let above = |marker: &Marker| arena::feet(marker.pos) + DVec3::Y * LIFT;
    let boards = [Shows::Wins, Shows::FinalKills, Shows::Level];
    for (shows, marker) in boards.into_iter().zip(of(Kind::Board)) {
        places.boards.push(BoardPlace::new(shows, above(marker)));
    }
    for marker in of(Kind::Stats).take(1) {
        places
            .boards
            .push(BoardPlace::new(Shows::Own, above(marker)));
    }
    places
}
