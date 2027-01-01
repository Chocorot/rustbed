//! Fireballs and TNT going off: who is thrown how far, who is hurt, and which
//! of the blocks that players placed are gone.

use std::collections::{HashSet, VecDeque};

use rand::Rng;
use valence::prelude::*;
use valence::protocol::packets::play::ExplosionS2c;
use valence::protocol::WritePacket;

use super::blocks::{beneath, is_bed};
use super::combat::{Cause, Hurt};
use super::matches::{Match, MatchId};
use super::motion::Trail;
use super::player::PlayerQuery;
use super::projectiles::Flight;
use super::signals::Exploded;
use super::{physics, GameSet};
use crate::config::{Gameplay, Projectiles};

/// An explosion that is about to happen. A projectile makes one.
#[derive(Clone, Copy, Debug)]
pub struct Blast {
    pub id: MatchId,
    pub owner: Option<Entity>,
    /// The team of the owner, who may have left since.
    pub team: Option<usize>,
    pub position: DVec3,
    /// A fire charge or TNT, which differ in strength.
    pub item: ItemKind,
}

/// Explosions that wait. Only so many happen in one tick.
#[derive(Resource, Default)]
pub struct Blasts(pub VecDeque<Blast>);

struct Strength {
    power: f32,
    damage: f32,
    push: f64,
    push_up: f64,
}

fn strength(rules: &Projectiles, item: ItemKind) -> Strength {
    if item == ItemKind::Tnt {
        Strength {
            power: rules.tnt_power,
            damage: rules.tnt_damage,
            push: rules.tnt_push,
            push_up: rules.tnt_push_up,
        }
    } else {
        Strength {
            power: rules.fireball_power,
            damage: rules.fireball_damage,
            push: rules.fireball_push,
            push_up: rules.fireball_push_up,
        }
    }
}

/// How well a block stands an explosion, by the vanilla numbers. Glass is the
/// blast-proof glass of Bed Wars.
pub fn resistance(state: BlockState) -> f64 {
    let name = state.to_kind().to_str();
    if name.ends_with("glass") || name.ends_with("glass_pane") {
        return f64::INFINITY;
    }
    if name.ends_with("_wool") {
        0.8
    } else if name.ends_with("_planks") || name.ends_with("_log") || name.ends_with("_wood") {
        3.0
    } else if name.ends_with("terracotta") {
        4.2
    } else if name == "end_stone" {
        9.0
    } else if name == "obsidian" || state.is_liquid() {
        1200.0
    } else if name == "ladder" {
        0.4
    } else if is_bed(state) {
        0.2
    } else {
        6.0
    }
}

/// The blocks that the rays of an explosion break, as vanilla casts them from
/// its middle to the faces of a cube of 16 points a side. `placed` says which
/// may go; the others still stop a ray.
pub fn broken(
    world: &impl physics::Solids,
    center: DVec3,
    power: f32,
    rng: &mut impl Rng,
    placed: impl Fn(BlockPos) -> bool,
) -> HashSet<BlockPos> {
    let mut broken = HashSet::new();
    if !center.is_finite() || !(0.0..=16.0).contains(&power) {
        return broken;
    }
    let edge = |i: i32| i == 0 || i == 15;
    for x in 0..16 {
        for y in 0..16 {
            for z in 0..16 {
                if !(edge(x) || edge(y) || edge(z)) {
                    continue;
                }
                let step = (DVec3::new(x.into(), y.into(), z.into()) / 15.0 * 2.0 - DVec3::ONE)
                    .normalize()
                    * 0.3;
                let mut left = f64::from(power) * (0.7 + rng.gen::<f64>() * 0.6);
                let mut point = center;
                while left > 0.0 {
                    let pos = physics::cell(point);
                    let Some(state) = world.state(pos) else {
                        break;
                    };
                    if !state.is_air() {
                        left -= (resistance(state) + 0.3) * 0.3;
                        if left > 0.0 && placed(pos) {
                            broken.insert(pos);
                        }
                    }
                    point += step;
                    left -= 0.225;
                }
            }
        }
    }
    broken
}

/// The part of a player's body that the middle of an explosion can see.
pub fn exposure(world: &impl physics::Solids, center: DVec3, feet: DVec3) -> f64 {
    // A little inside the body, or the floor that it stands on would hide it.
    let size = DVec3::new(0.598, 1.798, 0.598);
    let feet = feet + DVec3::Y * 0.001;
    let step = DVec3::ONE / (size * 2.0 + DVec3::ONE);
    let (mut seen, mut all) = (0, 0);
    let mut x = 0.0;
    while x <= 1.0 {
        let mut y = 0.0;
        while y <= 1.0 {
            let mut z = 0.0;
            while z <= 1.0 {
                let point = feet + DVec3::new(x - 0.5, y, z - 0.5) * size;
                seen += u32::from(physics::raycast(world, point, center).is_none());
                all += 1;
                z += step.z;
            }
            y += step.y;
        }
        x += step.x;
    }
    f64::from(seen) / f64::from(all)
}

/// What an explosion does to one player: the speed it adds in blocks per tick,
/// and the health it would take.
pub fn effect(
    world: &impl physics::Solids,
    rules: &Projectiles,
    blast: &Blast,
    feet: DVec3,
) -> Option<(DVec3, f32)> {
    let strength = strength(rules, blast.item);
    let reach = f64::from(strength.power) * 2.0;
    let distance = feet.distance(blast.position);
    if reach <= 0.0 || distance.is_nan() || distance > reach {
        return None;
    }
    let impact = (1.0 - distance / reach) * exposure(world, blast.position, feet);
    if impact <= 0.0 {
        return None;
    }
    let eye = physics::eye(feet, false);
    let away = (eye - blast.position).try_normalize().unwrap_or(DVec3::Y);
    let push = away * impact * DVec3::new(strength.push, strength.push_up, strength.push);
    let damage = f64::from(strength.damage) * (impact * impact + impact) / 2.0;
    Some((push, damage as f32))
}

fn explode(
    gameplay: Res<Gameplay>,
    mut blasts: ResMut<Blasts>,
    mut matches: Query<(&mut Match, &mut ChunkLayer), Without<Despawned>>,
    mut players: Query<(PlayerQuery, &Trail), Without<Despawned>>,
    mut charges: Query<&mut Flight>,
    mut hurts: EventWriter<Hurt>,
    mut exploded: EventWriter<Exploded>,
) {
    let rules = &gameplay.projectiles;
    for _ in 0..rules.explosions_per_tick {
        let Some(blast) = blasts.0.pop_front() else {
            break;
        };
        let Ok((mut game, mut layer)) = matches.get_mut(blast.id) else {
            continue;
        };
        if !game.playing() {
            continue;
        }
        let power = strength(rules, blast.item).power;
        // Who is shielded is judged before the shield may break.
        for (mut entry, trail) in &mut players {
            let packet = ExplosionS2c {
                pos: blast.position,
                strength: power,
                affected_blocks: Default::default(),
                player_motion: Vec3::ZERO,
            };
            if entry.player.match_id != Some(blast.id) {
                continue;
            }
            entry.client.write_packet(&packet);
            let Some(seat) = entry.player.alive() else {
                continue;
            };
            let feet = entry.position.0;
            let Some((push, damage)) = effect(&*layer, rules, &blast, feet) else {
                continue;
            };
            let own = blast.owner == Some(entry.entity);
            let friend = !own && blast.team == Some(seat.team);
            let velocity = (trail.velocity() + push) * 20.0;
            entry.client.set_velocity(velocity.as_vec3());
            entry.player.blown = true;
            entry.player.restart_fall(feet.y);
            // Teammates are thrown but not hurt.
            let damage = damage * if own { rules.self_damage } else { 1.0 };
            if !friend && damage > 0.0 {
                hurts.send(Hurt {
                    victim: entry.entity,
                    attacker: blast.owner,
                    cause: Cause::Explosion,
                    amount: damage,
                    knockback: None,
                });
            }
        }
        for mut charge in &mut charges {
            if charge.id == blast.id && charge.item == ItemKind::Tnt {
                if let Some((push, _)) = effect(&*layer, rules, &blast, charge.position) {
                    charge.velocity += push;
                }
            }
        }
        let gone = broken(
            &*layer,
            blast.position,
            power,
            &mut rand::thread_rng(),
            |pos| game.placed.contains(&pos),
        );
        for pos in gone {
            if layer.block(pos).is_some_and(|block| !is_bed(block.state)) {
                let beneath = beneath(&game, pos);
                game.set_block(&mut layer, pos, beneath);
                game.placed.remove(&pos);
            }
        }
        exploded.send(Exploded {
            id: blast.id,
            owner: blast.owner,
            position: blast.position,
        });
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Blasts>().add_systems(
        Update,
        explode
            .in_set(GameSet::Simulate)
            .after(super::projectiles::FlightSystems),
    );
}

#[cfg(test)]
mod tests;
