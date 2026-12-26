//! The bed bug and the dream defender: simple creatures that chase the nearest
//! enemy of the player who made them.

use valence::entity::entity::{CustomName, NameVisible};
use valence::entity::iron_golem::IronGolemEntityBundle;
use valence::entity::silverfish::SilverfishEntityBundle;
use valence::entity::{EntityStatus, EntityStatuses, HeadYaw, OnGround};
use valence::interact_block::InteractBlockEvent;
use valence::math::Aabb;
use valence::prelude::*;

use super::combat::{weapon_damage, Cause, Hurt};
use super::matches::{Match, MatchId, MatchScoped};
use super::player::{Player, PlayerQuery};
use super::signals::ProjectileLanded;
use super::utility::{aimed, correct, take_one};
use super::{physics, GameSet};
use crate::arena;
use crate::config::{Creatures, Gameplay};

/// Downward speed gained each tick, in blocks per tick.
const GRAVITY: f64 = 0.08;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Species {
    BedBug,
    DreamDefender,
}

struct Traits {
    name: &'static str,
    health: f32,
    damage: f32,
    /// Blocks per tick.
    speed: f64,
    seconds: i64,
    /// How many of them a player may have at once.
    most: usize,
    width: f64,
    height: f64,
}

impl Species {
    fn traits(self, rules: &Creatures) -> Traits {
        match self {
            Self::BedBug => Traits {
                name: "Bed Bug",
                health: rules.bed_bug_health,
                damage: rules.bed_bug_damage,
                speed: rules.bed_bug_speed,
                seconds: rules.bed_bug_seconds,
                most: rules.bed_bug_most,
                width: 0.4,
                height: 0.3,
            },
            Self::DreamDefender => Traits {
                name: "Dream Defender",
                health: rules.dream_defender_health,
                damage: rules.dream_defender_damage,
                speed: rules.dream_defender_speed,
                seconds: rules.dream_defender_seconds,
                most: rules.dream_defender_most,
                width: 1.4,
                height: 2.7,
            },
        }
    }
}

#[derive(Component)]
pub struct Mob {
    pub species: Species,
    pub owner: Entity,
    pub team: usize,
    pub health: f32,
    until: i64,
    next_blow: i64,
    fall: f64,
}

#[allow(clippy::too_many_arguments)] // All that a creature starts with.
fn spawn(
    commands: &mut Commands,
    rules: &Creatures,
    species: Species,
    id: MatchId,
    owner: Entity,
    team: usize,
    position: DVec3,
    tick: i64,
) {
    let kind = species.traits(rules);
    let mob = Mob {
        species,
        owner,
        team,
        health: kind.health,
        until: tick + kind.seconds * 20,
        next_blow: tick + rules.blow_ticks,
        fall: 0.0,
    };
    let name = CustomName(Some(label(kind.name, kind.seconds).into_text()));
    let position = Position::new(position);
    let layer = EntityLayerId(id);
    let entity = match species {
        Species::BedBug => commands
            .spawn(SilverfishEntityBundle {
                position,
                layer,
                entity_custom_name: name,
                entity_name_visible: NameVisible(true),
                ..Default::default()
            })
            .id(),
        Species::DreamDefender => commands
            .spawn(IronGolemEntityBundle {
                position,
                layer,
                entity_custom_name: name,
                entity_name_visible: NameVisible(true),
                ..Default::default()
            })
            .id(),
    };
    commands.entity(entity).insert((mob, MatchScoped(id)));
}

fn label(name: &str, seconds: i64) -> String {
    format!("{name} [{seconds}s]")
}

/// Whether the player may have another.
fn room(
    rules: &Creatures,
    mobs: &Query<&Mob, Without<Despawned>>,
    owner: Entity,
    species: Species,
) -> bool {
    let owned = mobs
        .iter()
        .filter(|mob| mob.owner == owner && mob.species == species);
    owned.count() < species.traits(rules).most
}

/// A bed bug comes out where the snowball lands.
fn hatch(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    players: Query<&Player, Without<Despawned>>,
    mobs: Query<&Mob, Without<Despawned>>,
    mut landed: EventReader<ProjectileLanded>,
) {
    let rules = &gameplay.creatures;
    for event in landed.read() {
        if event.item != ItemKind::Snowball || !matches.get(event.id).is_ok_and(Match::playing) {
            continue;
        }
        let team = players.get(event.owner).ok().and_then(|player| player.team);
        if let Some(team) = team.filter(|_| room(rules, &mobs, event.owner, Species::BedBug)) {
            spawn(
                &mut commands,
                rules,
                Species::BedBug,
                event.id,
                event.owner,
                team,
                event.position,
                server.current_tick(),
            );
        }
    }
}

fn summon(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<(&Match, &ChunkLayer), Without<Despawned>>,
    mobs: Query<&Mob, Without<Despawned>>,
    mut events: EventReader<InteractBlockEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    let rules = &gameplay.creatures;
    for event in events.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        let id = entry.layer.0;
        let Ok((game, layer)) = matches.get(id) else {
            continue;
        };
        let Some((slot, pos)) = aimed(&gameplay, layer, &entry, event) else {
            continue;
        };
        if entry.inventory.slot(slot).item != ItemKind::IronGolemSpawnEgg {
            continue;
        }
        let species = Species::DreamDefender;
        let free = layer.block(pos).is_some_and(|block| block.state.is_air());
        correct(&mut entry, layer, pos);
        let Some(team) = entry.player.team else {
            continue;
        };
        if !game.playing() || !free || !room(rules, &mobs, event.client, species) {
            continue;
        }
        take_one(&mut entry, slot);
        spawn(
            &mut commands,
            rules,
            species,
            id,
            event.client,
            team,
            arena::feet(pos),
            server.current_tick(),
        );
    }
}

type Hittable = (
    &'static mut Mob,
    &'static Position,
    &'static mut EntityStatuses,
    &'static EntityLayerId,
);

/// Players fight back with their hands and swords.
fn hit(
    gameplay: Res<Gameplay>,
    mut events: EventReader<InteractEntityEvent>,
    mut mobs: Query<Hittable, (Without<Despawned>, Without<Client>)>,
    clients: Query<PlayerQuery, Without<Despawned>>,
) {
    for event in events.read() {
        if event.interact != EntityInteraction::Attack {
            continue;
        }
        let Ok((mut mob, position, mut statuses, layer)) = mobs.get_mut(event.entity) else {
            continue;
        };
        let Ok(entry) = clients.get(event.client) else {
            continue;
        };
        let Some(seat) = entry.player.alive() else {
            continue;
        };
        let eye = physics::eye(entry.position.0, entry.entity_flags.sneaking());
        let kind = mob.species.traits(&gameplay.creatures);
        let near = position.0 + DVec3::Y * kind.height.min(eye.y - position.0.y).max(0.0);
        let reach = gameplay.combat.attack_reach + kind.width / 2.0;
        if seat.id != layer.0 || seat.team == mob.team || eye.distance_squared(near) > reach * reach
        {
            continue;
        }
        let item = entry.inventory.slot(entry.held.slot()).item;
        mob.health -= weapon_damage(&gameplay, item);
        statuses.trigger(EntityStatus::PlayAttackSound);
    }
}

#[allow(clippy::type_complexity)]
fn think(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<(&Match, &ChunkLayer), Without<Despawned>>,
    mut mobs: Query<
        (
            Entity,
            &mut Mob,
            &mut Position,
            &mut Look,
            &mut HeadYaw,
            &mut OnGround,
            &mut CustomName,
            &EntityLayerId,
        ),
        (Without<Despawned>, Without<Client>),
    >,
    players: Query<(Entity, &Player, &Position), With<Client>>,
    mut hurts: EventWriter<Hurt>,
) {
    let tick = server.current_tick();
    let rules = &gameplay.creatures;
    for (entity, mut mob, mut position, mut look, mut head, mut ground, mut name, layer) in
        &mut mobs
    {
        let Ok((game, chunk)) = matches.get(layer.0) else {
            continue;
        };
        let kind = mob.species.traits(rules);
        let here = players.get(mob.owner).is_ok_and(|(_, player, _)| {
            player.match_id == Some(layer.0) && player.team == Some(mob.team)
        });
        if !here || mob.health <= 0.0 || tick >= mob.until || position.0.y < game.map.void_height {
            commands.entity(entity).insert(Despawned);
            continue;
        }
        let left = (mob.until - tick + 19) / 20;
        let text = CustomName(Some(label(kind.name, left).into_text()));
        if *name != text {
            *name = text;
        }
        if !game.playing() {
            continue;
        }
        let target = players
            .iter()
            .filter(|(_, player, other)| {
                player
                    .alive()
                    .is_some_and(|seat| seat.id == layer.0 && seat.team != mob.team)
                    && other.0.distance_squared(position.0) <= rules.sight * rules.sight
            })
            .min_by(|a, b| {
                let [a, b] = [a, b].map(|player| player.2 .0.distance_squared(position.0));
                a.total_cmp(&b)
            });
        let mut step = DVec3::ZERO;
        if let Some((victim, _, other)) = target {
            let offset = other.0 - position.0;
            let flat = DVec3::new(offset.x, 0.0, offset.z);
            let distance = flat.length();
            let towards = flat.normalize_or_zero();
            let yaw = (-towards.x).atan2(towards.z).to_degrees() as f32;
            look.yaw = yaw;
            head.0 = yaw;
            let touching = kind.width / 2.0 + 0.8;
            if distance > touching * 0.8 {
                step = towards * kind.speed.min(distance);
            }
            if distance <= touching && offset.y.abs() < kind.height + 0.5 && tick >= mob.next_blow {
                mob.next_blow = tick + rules.blow_ticks;
                hurts.send(Hurt {
                    victim,
                    attacker: Some(mob.owner),
                    cause: Cause::Mob,
                    amount: kind.damage,
                    knockback: Some(towards.as_vec3() * 6.0 + Vec3::Y * 5.0),
                });
            }
        }
        mob.fall -= GRAVITY;
        step.y = mob.fall;
        let body =
            Aabb::from_bottom_size(position.0, DVec3::new(kind.width, kind.height, kind.width));
        let motion = physics::collide(chunk, body, step);
        let landed = motion.hit[1] && mob.fall < 0.0;
        if motion.hit[1] {
            mob.fall = 0.0;
        }
        // Hop over what is in the way.
        if landed && (motion.hit[0] || motion.hit[2]) {
            mob.fall = 0.45;
        }
        if motion.offset != DVec3::ZERO {
            position.0 += motion.offset;
        }
        if ground.0 != landed {
            ground.0 = landed;
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (summon, hit).in_set(GameSet::Act))
        .add_systems(Update, (hatch, think).chain().in_set(GameSet::Simulate));
}

#[cfg(test)]
mod tests;
