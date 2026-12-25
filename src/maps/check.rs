//! What is wrong or doubtful about a map, in words for its maker.

use valence::prelude::*;

use crate::map::Blocks;

/// The heights that 1.8 clients can see.
pub const LOWEST: i32 = 0;
pub const HIGHEST: i32 = 255;
/// How far below a marker the ground may be.
const DROP: i32 = 4;

#[derive(Clone, Debug)]
pub struct Finding {
    /// The map cannot be played until this is put right.
    pub error: bool,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Findings(pub Vec<Finding>);

/// A position as F3 shows it.
pub fn at(pos: BlockPos) -> String {
    format!("{} {} {}", pos.x, pos.y, pos.z)
}

impl Findings {
    pub fn error(&mut self, text: impl Into<String>) {
        self.add(true, text.into());
    }

    pub fn warn(&mut self, text: impl Into<String>) {
        self.add(false, text.into());
    }

    fn add(&mut self, error: bool, text: String) {
        // A hostile map must not fill the console.
        if self.0.len() < 200 {
            self.0.push(Finding { error, text });
        }
    }

    pub fn playable(&self) -> bool {
        self.0.iter().all(|finding| !finding.error)
    }

    /// Whether a player or keeper can stand at a marker.
    pub fn stands(&mut self, blocks: &Blocks, pos: BlockPos, what: &str, vital: bool) {
        let solid = |y| !open(blocks.get(BlockPos::new(pos.x, y, pos.z)));
        if !(LOWEST..HIGHEST).contains(&pos.y) {
            self.error(format!(
                "{what} at {} is outside the heights {LOWEST} to {HIGHEST}",
                at(pos)
            ));
        } else if solid(pos.y) || solid(pos.y + 1) {
            self.add(vital, format!("{what} at {} is inside a block", at(pos)));
        } else if !(pos.y - DROP..pos.y).any(solid) {
            self.add(vital, format!("{what} at {} is over the void", at(pos)));
        }
    }
}

/// Whether a player can be where this block is.
pub fn open(state: BlockState) -> bool {
    state.collision_shapes().next().is_none()
}
