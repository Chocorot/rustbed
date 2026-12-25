//! Sight and collision against blocks, by the shapes that the game gives them.

use valence::math::Aabb;
use valence::prelude::*;

/// Anything that can be asked for the block at a place.
pub trait Solids {
    /// `None` where there is no world.
    fn state(&self, pos: BlockPos) -> Option<BlockState>;
}

impl Solids for ChunkLayer {
    fn state(&self, pos: BlockPos) -> Option<BlockState> {
        self.block(pos).map(|block| block.state)
    }
}

impl Solids for crate::map::Blocks {
    fn state(&self, pos: BlockPos) -> Option<BlockState> {
        Some(self.get(pos))
    }
}

fn cell(point: DVec3) -> BlockPos {
    let cell = point.floor().as_ivec3();
    BlockPos::new(cell.x, cell.y, cell.z)
}

fn corner(pos: BlockPos) -> DVec3 {
    DVec3::new(f64::from(pos.x), f64::from(pos.y), f64::from(pos.z))
}

/// Whether a point is inside the solid part of its block.
pub fn solid_at(state: BlockState, point: DVec3) -> bool {
    let local = point - point.floor();
    state
        .collision_shapes()
        .any(|shape| local.cmpge(shape.min()).all() && local.cmple(shape.max()).all())
}

/// Whether nothing is in the way from `start` to `target`. The block that is
/// looked at does not count. Outside the world nothing can be seen.
pub fn line_of_sight(
    world: &impl Solids,
    start: DVec3,
    target: DVec3,
    target_block: Option<BlockPos>,
) -> bool {
    let offset = target - start;
    let samples = (offset.length() * 8.0).ceil() as i32;
    (1..samples).all(|step| {
        let point = start + offset * (f64::from(step) / f64::from(samples));
        let block = cell(point);
        Some(block) == target_block
            || world
                .state(block)
                .is_some_and(|state| !solid_at(state, point))
    })
}

/// Releases disagree on the height of a sneaking player's eyes: 1.27 from 1.14
/// and 1.54 before. This is in between.
pub fn eye(position: DVec3, sneaking: bool) -> DVec3 {
    position + DVec3::Y * if sneaking { 1.4 } else { 1.62 }
}

/// The space that a player takes up.
pub fn body(position: DVec3, sneaking: bool) -> Aabb {
    let height = if sneaking { 1.5 } else { 1.8 };
    Aabb::from_bottom_size(position, DVec3::new(0.6, height, 0.6))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// How far the box can go.
    pub offset: DVec3,
    /// The directions in which a block stopped it.
    pub hit: [bool; 3],
}

/// Moves a box through the world until blocks stop it, one direction at a time
/// as the game does: up or down first.
#[allow(dead_code)] // For falling items and projectiles.
pub fn collide(world: &impl Solids, body: Aabb, movement: DVec3) -> Motion {
    const SLACK: f64 = 1e-7;
    let (mut min, mut max) = (body.min(), body.max());
    let low = cell(min.min(min + movement));
    let high = cell(max.max(max + movement));
    let mut solids = Vec::new();
    for x in low.x..=high.x {
        // Fences reach half a block above their own.
        for y in low.y - 1..=high.y {
            for z in low.z..=high.z {
                let pos = BlockPos::new(x, y, z);
                let Some(state) = world.state(pos) else {
                    continue;
                };
                solids.extend(
                    state
                        .collision_shapes()
                        .map(|shape| (corner(pos) + shape.min(), corner(pos) + shape.max())),
                );
            }
        }
    }

    let mut motion = Motion {
        offset: DVec3::ZERO,
        hit: [false; 3],
    };
    for axis in [1, 0, 2] {
        let mut distance = movement[axis];
        if distance == 0.0 {
            continue;
        }
        for &(low, high) in &solids {
            let overlaps = (0..3)
                .filter(|&other| other != axis)
                .all(|other| min[other] < high[other] - SLACK && max[other] > low[other] + SLACK);
            if !overlaps {
                continue;
            }
            if distance > 0.0 && low[axis] >= max[axis] - SLACK {
                distance = distance.min((low[axis] - max[axis]).max(0.0));
            } else if distance < 0.0 && high[axis] <= min[axis] + SLACK {
                distance = distance.max((high[axis] - min[axis]).min(0.0));
            }
        }
        motion.hit[axis] = distance != movement[axis];
        motion.offset[axis] = distance;
        min[axis] += distance;
        max[axis] += distance;
    }
    motion
}

#[cfg(test)]
mod tests;
