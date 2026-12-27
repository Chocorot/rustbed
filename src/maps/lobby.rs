//! The lobby: a map with markers of its own.

use valence::prelude::*;

use super::check::{at, open, Findings, HIGHEST, LOWEST};
use super::markers::{Kind, Marker};
use super::places::{BoardPlace, NpcPlace, Places, Shows, Spot, LIFT};
use super::source::Source;
use crate::arena::{self, Mode};
use crate::map::{chunk_of, BlockEntities, Blocks, Chunks};

/// The world that players arrive in and return to.
#[derive(Resource, Clone)]
pub struct Lobby {
    /// The name of its folder.
    pub name: String,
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
    name: &str,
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
    let marked = own.as_ref().and_then(|own| own.spawn).or(sign);
    let Some(spawn) = marked.or_else(|| somewhere(&source, markers)) else {
        findings.error("nowhere to stand: the world is empty near x 0, z 0");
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
    for gate in &places.gates {
        let what = format!("where the gate {} leads", gate.id);
        findings.stands(&source.blocks, gate.leads.at.into(), &what, false);
    }
    let mut lobby = Lobby {
        name: name.into(),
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

/// A place for players in a world that does not say one: where they would wait
/// for a match, or on top of whatever is closest to the middle.
fn somewhere(source: &Source, markers: &[Marker]) -> Option<Spot> {
    const FAR: i32 = 64;
    let marker = |kind| markers.iter().find(|marker| marker.kind == kind);
    if let Some(found) = marker(Kind::Waiting).or(marker(Kind::Center)) {
        return Some(Spot {
            at: arena::feet(found.pos),
            yaw: found.yaw,
        });
    }
    let mut columns: Vec<_> = (-FAR..=FAR)
        .flat_map(|x| (-FAR..=FAR).map(move |z| (x, z)))
        .collect();
    columns.sort_by_key(|(x, z)| x * x + z * z);
    let top = |(x, z)| {
        let ground = |y: &i32| !open(source.blocks.get(BlockPos::new(x, *y, z)));
        let y = (LOWEST..HIGHEST - 2).rev().find(ground)?;
        let at = arena::feet(BlockPos::new(x, y + 1, z));
        Some(Spot { at, yaw: 0.0 })
    };
    columns.into_iter().find_map(top)
}

/// What the signs of a lobby stand for.
fn of_signs(markers: &[Marker], findings: &mut Findings) -> Places {
    let of = |kind| markers.iter().filter(move |marker| marker.kind == kind);
    let mut places = Places::default();
    for marker in of(Kind::Play) {
        let Some(mode) = Mode::find(&marker.detail) else {
            let modes: Vec<_> = Mode::all().iter().map(|mode| mode.short()).collect();
            findings.warn(format!(
                "[play] at {} names no mode: write one of {}",
                at(marker.pos),
                modes.join(", ")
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
    for mode in Mode::all() {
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
