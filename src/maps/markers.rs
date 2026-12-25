//! The signs that mark places in a map. Line 1 is the kind, line 2 the team or
//! detail. The signs vanish.

use valence::prelude::*;

use super::check::{at, Findings};
use super::source::{Sign, Source};
use crate::arena::TeamColor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Spawn,
    Generator,
    Shop,
    Upgrades,
    Waiting,
    Center,
    Corner,
    Lobby,
    Play,
    Stats,
    Board,
}

const KINDS: [(&str, Kind); 12] = [
    ("spawn", Kind::Spawn),
    ("generator", Kind::Generator),
    ("shop", Kind::Shop),
    ("upgrades", Kind::Upgrades),
    ("waiting", Kind::Waiting),
    ("center", Kind::Center),
    ("centre", Kind::Center),
    ("corner", Kind::Corner),
    ("lobby", Kind::Lobby),
    ("play", Kind::Play),
    ("stats", Kind::Stats),
    ("board", Kind::Board),
];

pub struct Marker {
    pub kind: Kind,
    /// The second line.
    pub detail: String,
    pub pos: BlockPos,
    pub yaw: f32,
}

/// What a sign's words mean, without spaces and in small letters.
fn plain(line: &str) -> String {
    let letters = line.chars().filter(|c| !c.is_whitespace());
    letters.flat_map(char::to_lowercase).take(64).collect()
}

pub fn team(text: &str) -> Option<TeamColor> {
    Some(match plain(text).as_str() {
        "red" => TeamColor::Red,
        "blue" => TeamColor::Blue,
        "green" | "lime" => TeamColor::Green,
        "yellow" => TeamColor::Yellow,
        "aqua" | "cyan" => TeamColor::Aqua,
        "white" => TeamColor::White,
        "pink" => TeamColor::Pink,
        "gray" | "grey" => TeamColor::Gray,
        _ => return None,
    })
}

/// Takes the marker signs out of the map. Other signs stay.
pub fn take(source: &mut Source, findings: &mut Findings) -> Vec<Marker> {
    let mut signs = std::mem::take(&mut source.signs);
    // The same signs give the same result, whatever order they were read in.
    signs.sort_by_key(|sign| (sign.pos.x, sign.pos.y, sign.pos.z));
    let mut markers = Vec::new();
    for sign in signs {
        let first = plain(&sign.lines[0]);
        let Some(word) = first.strip_prefix('[').and_then(|w| w.strip_suffix(']')) else {
            continue;
        };
        let Some(&(_, kind)) = KINDS.iter().find(|(name, _)| *name == word) else {
            findings.warn(format!(
                "the sign at {} says [{}], which means nothing",
                at(sign.pos),
                word.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
            ));
            continue;
        };
        markers.push(marker(kind, &sign));
        source.blocks.set(sign.pos, BlockState::AIR);
        source.entities.remove(&sign.pos);
    }
    markers
}

fn marker(kind: Kind, sign: &Sign) -> Marker {
    Marker {
        kind,
        detail: sign.lines[1].clone(),
        pos: sign.pos,
        yaw: sign.yaw,
    }
}
