//! Hitting, blocking and damage. Everything that hurts sends a `Hurt`.

use valence::event_loop::PacketEvent;
use valence::prelude::*;
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::{
    DamageTiltS2c, EntityDamageS2c, PlayerActionC2s, PlayerInteractItemC2s, UpdateSelectedSlotC2s,
};
use valence::protocol::{VarInt, WritePacket};

use super::matches::Match;
use super::player::{self, PlayerQuery, PlayerQueryItem};
use super::signals::{PlayerDied, PlayerHurt};
use super::{items, physics, GameSet};
use crate::config::Gameplay;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Melee,
    Fall,
    /// Kills whatever the protection.
    Void,
    #[allow(dead_code)] // For bows and thrown items.
    Projectile,
    #[allow(dead_code)] // For fireballs and TNT.
    Explosion,
    #[allow(dead_code)] // For fire.
    Fire,
}

/// The one way to damage a player.
#[derive(Event, Clone, Copy, Debug)]
pub struct Hurt {
    pub victim: Entity,
    pub attacker: Option<Entity>,
    pub cause: Cause,
    pub amount: f32,
    /// The velocity that a fresh hit gives the victim, in blocks per second.
    pub knockback: Option<Vec3>,
}

impl Hurt {
    pub fn lethal(victim: Entity, cause: Cause) -> Self {
        Self {
            victim,
            attacker: None,
            cause,
            amount: f32::MAX,
            knockback: None,
        }
    }
}

/// Notes sprinting and raising or lowering a sword.
fn inputs(
    matches: Query<&Match, Without<Despawned>>,
    mut packets: EventReader<PacketEvent>,
    mut sprint: EventReader<SprintEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
    for event in sprint.read() {
        if let Ok(mut entry) = clients.get_mut(event.client) {
            entry.player.sprinting = event.state == SprintState::Start;
        }
    }
    for event in packets.read() {
        let Ok(mut entry) = clients.get_mut(event.client) else {
            continue;
        };
        if let Some(use_item) = event.decode::<PlayerInteractItemC2s>() {
            let playing = entry
                .player
                .alive()
                .is_some_and(|seat| matches.get(seat.id).is_ok_and(Match::playing));
            if playing
                && items::is_sword(entry.inventory.slot(entry.held.slot()).item)
                && (use_item.hand == Hand::Main
                    || entry.inventory.slot(items::OFF_HAND).item == ItemKind::Shield)
            {
                entry.player.block_slot = Some(entry.held.slot());
                entry.flags.set_using_item(true);
                entry.flags.set_off_hand_active(use_item.hand == Hand::Off);
            }
        } else if event.decode::<UpdateSelectedSlotC2s>().is_some()
            || event
                .decode::<PlayerActionC2s>()
                .is_some_and(|packet| packet.action == PlayerAction::ReleaseUseItem)
        {
            clear_block(&mut entry);
        }
    }
}

pub fn clear_block(entry: &mut PlayerQueryItem) {
    entry.player.block_slot = None;
    entry.flags.set_using_item(false);
}

/// Checks each attack and works out what it does.
fn melee(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<(&Match, &ChunkLayer), Without<Despawned>>,
    mut events: EventReader<InteractEntityEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut hurts: EventWriter<Hurt>,
) {
    let tick = server.current_tick();
    let rules = &gameplay.combat;
    for event in events.read() {
        if event.interact != EntityInteraction::Attack {
            continue;
        }
        let Ok([attacker, victim]) = clients.get_many_mut([event.client, event.entity]) else {
            continue;
        };
        let (Some(attacking), Some(defending)) = (attacker.player.alive(), victim.player.alive())
        else {
            continue;
        };
        if attacking.id != defending.id
            || attacking.team == defending.team
            || tick < victim.player.protected_until
        {
            continue;
        }
        let Ok((game, chunk)) = matches.get(attacking.id) else {
            continue;
        };
        if !game.playing() {
            continue;
        }
        let offset = victim.position.0 - attacker.position.0;
        if !offset.is_finite() {
            continue;
        }
        let eye = physics::eye(attacker.position.0, attacker.entity_flags.sneaking());
        let body = physics::body(victim.position.0, victim.entity_flags.sneaking());
        let (min, max) = (body.min(), body.max());
        let nearest = eye.clamp(min, max);
        if eye.distance_squared(nearest) > rules.attack_reach.powi(2) {
            continue;
        }
        let middle = (min + max) * 0.5;
        let visible = [nearest, middle, middle.with_y(min.y), middle.with_y(max.y)]
            .iter()
            .any(|&point| physics::line_of_sight(chunk, eye, point, None));
        if !visible {
            continue;
        }

        let item = attacker.inventory.slot(attacker.held.slot()).item;
        let mut damage = items::sword_damage(&gameplay, item);
        if !attacker.ground.0
            && !attacker.player.sprinting
            && attacker.player.fall_peak - attacker.position.0.y > 0.05
        {
            damage *= rules.critical_multiplier;
        }
        if items::is_sword(item) && game.teams[attacking.team].upgrades.sharpness {
            damage += rules.sharpness_bonus;
        }
        if victim.player.block_slot == Some(victim.held.slot())
            && items::is_sword(victim.inventory.slot(victim.held.slot()).item)
        {
            damage = (damage + 1.0) * 0.5;
        }
        let direction = DVec3::new(offset.x, 0.0, offset.z)
            .normalize_or_zero()
            .as_vec3();
        let sideways = if attacker.player.sprinting {
            rules.sprint_knockback
        } else {
            rules.knockback
        };
        hurts.send(Hurt {
            victim: event.entity,
            attacker: Some(event.client),
            cause: Cause::Melee,
            amount: damage,
            knockback: Some(direction * sideways + Vec3::Y * rules.knockback_up),
        });
    }
}

/// Takes health, honouring the hurt window: within it only the extra damage of
/// a stronger hit applies. Returns the health taken, and whether it was a fresh
/// hit.
fn take(entry: &mut PlayerQueryItem, damage: f32, window: i64, tick: i64) -> Option<(f32, bool)> {
    let fresh = tick >= entry.player.hurt_until;
    let taken = if fresh {
        entry.player.hurt_until = tick + window;
        damage
    } else {
        damage - entry.player.last_damage
    };
    if taken <= 0.0 {
        return None;
    }
    entry.player.last_damage = damage;
    let taken = taken.min(entry.player.health);
    entry.player.health -= taken;
    Some((taken, fresh))
}

#[derive(bevy_ecs::system::SystemParam)]
struct Outcomes<'w> {
    hurt: EventWriter<'w, PlayerHurt>,
    died: EventWriter<'w, PlayerDied>,
}

/// Applies every `Hurt` of the tick, in the order sent.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn damage(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    registries: Res<valence::registry::RegistryCodec>,
    mut hurts: EventReader<Hurt>,
    mut clients: Query<(Entity, PlayerQuery), Without<Despawned>>,
    mut outcomes: Outcomes,
) {
    let tick = server.current_tick();
    for hurt in hurts.read() {
        // The attacker, unless a blow earlier in this tick took them out.
        let attacker = hurt
            .attacker
            .and_then(|entity| clients.get(entity).ok())
            .map(|(_, a)| {
                (
                    a.player.alive(),
                    a.entity_id.get(),
                    a.position.0,
                    a.look.yaw,
                )
            });
        if hurt.cause == Cause::Melee && attacker.is_none_or(|(seat, ..)| seat.is_none()) {
            continue;
        }
        let Ok((_, mut victim)) = clients.get_mut(hurt.victim) else {
            continue;
        };
        let Some(seat) = victim.player.alive() else {
            continue;
        };
        let Some(game) = matches.get(seat.id).ok().filter(|game| game.playing()) else {
            continue;
        };
        if hurt.cause != Cause::Void && tick < victim.player.protected_until {
            continue;
        }
        let taken = if hurt.cause == Cause::Void {
            let health = std::mem::take(&mut victim.player.health);
            Some((health, true))
        } else {
            take(&mut victim, hurt.amount, gameplay.combat.hurt_ticks, tick)
        };
        let Some((amount, fresh)) = taken else {
            continue;
        };
        if let Some(entity) = hurt.attacker.filter(|a| *a != hurt.victim) {
            victim.player.attackers.retain(|(a, _)| *a != entity);
            victim.player.attackers.push((entity, tick));
        }
        let lethal = victim.player.health <= 0.0;
        outcomes.hurt.send(PlayerHurt {
            id: seat.id,
            victim: hurt.victim,
            attacker: hurt.attacker,
            cause: hurt.cause,
            amount,
            fresh,
            lethal,
        });
        if lethal {
            let death = player::die(
                &mut commands,
                hurt.victim,
                &mut victim,
                game,
                hurt.cause,
                hurt.attacker,
                &gameplay,
                tick,
            );
            outcomes.died.send(death);
            continue;
        }
        player::send_health(&mut victim.client, victim.player.health);
        if !fresh {
            continue;
        }
        if let Some(velocity) = hurt.knockback {
            victim.client.set_velocity(velocity);
        }
        if let (Cause::Melee, Some((_, attacker_id, from, _))) = (hurt.cause, attacker) {
            let source = VarInt(attacker_id + 1);
            let source_type_id = registries
                .registry(ident!("damage_type"))
                .iter()
                .position(|kind| kind.name.as_str() == "minecraft:player_attack")
                .expect("player attack damage type exists");
            let packet = EntityDamageS2c {
                entity_id: VarInt(victim.entity_id.get()),
                source_type_id: VarInt(source_type_id as i32),
                source_cause_id: source,
                source_direct_id: source,
                source_pos: None,
            };
            let offset = victim.position.0 - from;
            victim.client.write_packet(&EntityDamageS2c {
                entity_id: VarInt(0),
                ..packet
            });
            let tilt = DamageTiltS2c {
                entity_id: VarInt(0),
                yaw: offset.z.atan2(offset.x).to_degrees() as f32 - victim.look.yaw,
            };
            victim.client.write_packet(&tilt);
            for (entity, mut entry) in &mut clients {
                if entity != hurt.victim && entry.player.match_id == Some(seat.id) {
                    entry.client.write_packet(&packet);
                }
            }
            // Sprinting counts for one hit.
            if let Some(Ok((_, mut entry))) = hurt.attacker.map(|a| clients.get_mut(a)) {
                entry.player.sprinting = false;
            }
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<Hurt>().add_systems(
        Update,
        (
            inputs.in_set(GameSet::Input),
            melee.in_set(GameSet::Act),
            damage.in_set(GameSet::Damage),
        ),
    );
}

#[cfg(test)]
mod tests;
