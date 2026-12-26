//! Hitting, blocking and damage. Everything that hurts sends a `Hurt`.

use valence::event_loop::{EventLoopUpdate, PacketEvent};
use valence::keepalive::Ping;
use valence::layer::Layer;
use valence::prelude::*;
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::{
    DamageTiltS2c, EntityAnimationS2c, EntityDamageS2c, PlayerActionC2s, PlayerInteractItemC2s,
    UpdateSelectedSlotC2s,
};
use valence::protocol::status_effects::StatusEffect;
use valence::protocol::{VarInt, WritePacket};

use super::effects::Effects;
use super::matches::Match;
use super::motion::Trail;
use super::player::{self, Player, PlayerQuery, PlayerQueryItem};
use super::signals::{PlayerDied, PlayerHurt};
use super::{items, physics, GameSet};
use crate::config::{Combat, Gameplay};

/// The animation that shows the sparks of a critical hit.
const CRITICAL: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Melee,
    Fall,
    /// Kills whatever the protection.
    Void,
    Projectile,
    /// A bed bug, a Dream Defender or a dragon.
    Mob,
    Explosion,
    Fire,
    /// Of an op. It is nobody's kill, and nothing protects from it.
    Operator,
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

/// An attack as the client made it. A client that hits while it sprints stops
/// sprinting at once, often within the same tick, so what counts is noted when
/// the attack arrives.
#[derive(Event, Clone, Copy, Debug)]
struct Swing {
    attacker: Entity,
    target: Entity,
    sprinting: bool,
}

/// Runs for every packet, so that sprinting and attacks stay in the order in
/// which the client sent them.
fn swings(
    mut sprint: EventReader<SprintEvent>,
    mut attacks: EventReader<InteractEntityEvent>,
    mut players: Query<&mut Player, Without<Despawned>>,
    mut swings: EventWriter<Swing>,
) {
    for event in sprint.read() {
        if let Ok(mut player) = players.get_mut(event.client) {
            player.sprinting = event.state == SprintState::Start;
            player.sprint_renewed = player.sprinting;
        }
    }
    for event in attacks.read() {
        if event.interact != EntityInteraction::Attack {
            continue;
        }
        if let Ok(mut player) = players.get_mut(event.client) {
            player.sprint_renewed = false;
            swings.send(Swing {
                attacker: event.client,
                target: event.entity,
                sprinting: player.sprinting,
            });
        }
    }
}

/// Notes raising or lowering a sword.
fn inputs(
    matches: Query<&Match, Without<Despawned>>,
    mut packets: EventReader<PacketEvent>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
) {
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

/// The attack damage of what is in the hand, before anything adds to it.
pub fn weapon_damage(gameplay: &Gameplay, item: ItemKind) -> f32 {
    use ItemKind::*;
    // A tool hits like the sword of its material, less a little.
    let (sword, less) = match item {
        WoodenAxe | GoldenAxe => (WoodenSword, 1.0),
        StoneAxe => (StoneSword, 1.0),
        IronAxe => (IronSword, 1.0),
        DiamondAxe => (DiamondSword, 1.0),
        WoodenPickaxe | GoldenPickaxe => (WoodenSword, 2.0),
        StonePickaxe => (StoneSword, 2.0),
        IronPickaxe => (IronSword, 2.0),
        DiamondPickaxe => (DiamondSword, 2.0),
        WoodenShovel | GoldenShovel => (WoodenSword, 3.0),
        StoneShovel => (StoneSword, 3.0),
        IronShovel => (IronSword, 3.0),
        DiamondShovel => (DiamondSword, 3.0),
        GoldenSword => (WoodenSword, 0.0),
        other => (other, 0.0),
    };
    (items::sword_damage(gameplay, sword) - less).max(0.0)
}

/// Whether the team's sharpness reaches this weapon.
fn sharpens(item: ItemKind) -> bool {
    items::is_sword(item) || item.to_str().ends_with("_axe")
}

/// The velocity, in blocks per second, that a hit gives: part of what the victim
/// had (`motion`, in blocks per tick), a push away along `away` and up, and for
/// each extra level (a sprint, Knockback) a push where the attacker looks.
pub fn knockback(rules: &Combat, motion: DVec3, away: DVec3, yaw: f32, levels: u8) -> Vec3 {
    let kept = motion.as_vec3() * 20.0 * rules.motion_kept;
    let away = DVec3::new(away.x, 0.0, away.z)
        .normalize_or_zero()
        .as_vec3();
    let mut velocity = kept + away * rules.knockback;
    velocity.y = (velocity.y + rules.knockback_up).min(rules.knockback_up_max);
    if levels > 0 {
        let yaw = yaw.to_radians();
        let look = Vec3::new(-yaw.sin(), 0.0, yaw.cos());
        velocity += look * rules.sprint_knockback * f32::from(levels);
        velocity.y += rules.sprint_knockback_up;
    }
    if velocity.is_finite() {
        velocity
    } else {
        Vec3::ZERO
    }
}

/// How far back a hit looks for its target: the attacker's ping, and the two
/// ticks over which clients smooth the movement of others.
fn rewind(rules: &Combat, ping: i32) -> usize {
    let late = i64::from(ping.max(0)) / 50 + 2;
    late.clamp(0, rules.rewind_ticks.max(0)) as usize
}

#[derive(bevy_ecs::system::SystemParam)]
struct Melee<'w, 's> {
    trails: Query<'w, 's, &'static Trail>,
    pings: Query<'w, 's, &'static Ping>,
    effects: Query<'w, 's, &'static Effects>,
    layers: Query<'w, 's, &'static mut EntityLayer>,
    hurts: EventWriter<'w, Hurt>,
}

/// Whether the attacker's eye reaches and sees a player who stands here.
fn reaches(rules: &Combat, chunk: &ChunkLayer, eye: DVec3, at: DVec3, sneaking: bool) -> bool {
    let body = physics::body(at, sneaking);
    let (min, max) = (body.min(), body.max());
    let nearest = eye.clamp(min, max);
    if eye.distance_squared(nearest) > rules.attack_reach.powi(2) {
        return false;
    }
    let middle = (min + max) * 0.5;
    [nearest, middle, middle.with_y(min.y), middle.with_y(max.y)]
        .iter()
        .any(|&point| physics::line_of_sight(chunk, eye, point, None))
}

/// Checks each attack and works out what it does.
fn melee(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<(&Match, &ChunkLayer), Without<Despawned>>,
    mut swings: EventReader<Swing>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut world: Melee,
) {
    let tick = server.current_tick();
    let rules = &gameplay.combat;
    for swing in swings.read() {
        let Ok([mut attacker, victim]) = clients.get_many_mut([swing.attacker, swing.target])
        else {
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
        if !game.playing() || !(victim.position.0 - attacker.position.0).is_finite() {
            continue;
        }
        let eye = physics::eye(attacker.position.0, attacker.entity_flags.sneaking());
        let sneaking = victim.entity_flags.sneaking();
        let ping = world.pings.get(swing.attacker).map_or(0, |ping| ping.0);
        let trail = world.trails.get(swing.target).ok();
        let past = (1..=rewind(rules, ping)).filter_map(|ago| Some(trail?.back(ago)));
        let reached = std::iter::once(victim.position.0)
            .chain(past)
            .any(|at| reaches(rules, chunk, eye, at, sneaking));
        if !reached {
            continue;
        }

        // Fighting ends the protection of a new life.
        attacker.player.protected_until = attacker.player.protected_until.min(tick);
        let held = attacker.inventory.slot(attacker.held.slot());
        let item = held.item;
        let effects = world.effects.get(swing.attacker).ok();
        let level = |effect| effects.map_or(0, |effects| effects.level(effect));
        let mut damage = weapon_damage(&gameplay, item);
        damage *= 1.0 + rules.strength_per_level * f32::from(level(StatusEffect::Strength));
        let critical = !attacker.ground.0
            && attacker.player.fall_peak - attacker.position.0.y > 0.05
            && level(StatusEffect::Blindness) == 0
            && !physics::breaks_fall(chunk, attacker.position.0);
        if critical {
            damage *= rules.critical_multiplier;
            if tick >= victim.player.hurt_until {
                // Valence sends every animation as a swing of the arm.
                if let Ok(mut layer) = world.layers.get_mut(attacking.id) {
                    let mut near = layer.view_writer(victim.position.0);
                    near.write_packet(&EntityAnimationS2c {
                        entity_id: VarInt(victim.entity_id.get()),
                        animation: CRITICAL,
                    });
                }
            }
        }
        if sharpens(item) {
            let team = u8::from(game.teams[attacking.team].upgrades.sharpness);
            let own = items::enchantment(held, "sharpness").clamp(0, 10) as u8;
            damage += rules.sharpness_bonus * f32::from(team.max(own));
        }
        let extra = items::enchantment(held, "knockback").clamp(0, 10) as u8;
        let levels = extra + u8::from(swing.sprinting);
        let motion = trail.map_or(DVec3::ZERO, Trail::velocity);
        let mut away = victim.position.0 - attacker.position.0;
        if away.x == 0.0 && away.z == 0.0 {
            away = attacker.look.vec().as_dvec3();
        }
        world.hurts.send(Hurt {
            victim: swing.target,
            attacker: Some(swing.attacker),
            cause: Cause::Melee,
            amount: damage,
            knockback: Some(knockback(rules, motion, away, attacker.look.yaw, levels)),
        });
    }
}

/// What stands between a blow and the health of the one who takes it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Defence {
    pub blocking: bool,
    /// The armor points of what is worn.
    pub armor: u32,
    /// The protection factor of all pieces together.
    pub protection: u32,
    pub resistance: u8,
}

/// The armor points of an item, by the 1.8 table.
pub fn armor_points(item: ItemKind) -> u32 {
    use ItemKind::*;
    match item {
        LeatherHelmet | LeatherBoots | GoldenBoots | ChainmailBoots => 1,
        LeatherLeggings | GoldenHelmet | ChainmailHelmet | IronHelmet | IronBoots
        | TurtleHelmet => 2,
        LeatherChestplate | GoldenLeggings | DiamondHelmet | DiamondBoots => 3,
        ChainmailLeggings => 4,
        GoldenChestplate | ChainmailChestplate | IronLeggings => 5,
        IronChestplate | DiamondLeggings => 6,
        DiamondChestplate => 8,
        _ => 0,
    }
}

/// What one armor piece with Protection counts for, by the 1.8 formula.
fn protection_factor(level: u32) -> u32 {
    if level == 0 {
        0
    } else {
        (6 + level * level) / 4 // floor((6 + l*l) / 3 * 0.75)
    }
}

/// The armor slots of the player's own window: head, chest, legs, feet.
pub const ARMOR_SLOTS: std::ops::RangeInclusive<u16> = 5..=8;

/// What a player wears and does against a blow. `team_protection` is the level
/// of the team upgrade, which counts on every piece worn.
pub fn defence(inventory: &Inventory, team_protection: u8) -> Defence {
    let mut defence = Defence::default();
    for slot in ARMOR_SLOTS {
        let piece = inventory.slot(slot);
        let points = armor_points(piece.item);
        if piece.is_empty() || points == 0 {
            continue;
        }
        let own = items::enchantment(piece, "protection").clamp(0, 10) as u32;
        defence.armor += points;
        defence.protection += protection_factor(own.max(team_protection.into()));
    }
    defence
}

/// The health that a blow of `damage` takes, by the 1.8 rules in their order:
/// a blocking sword, armor, Resistance, Protection.
pub fn reduce(rules: &Combat, damage: f32, cause: Cause, defence: Defence) -> f32 {
    let blow = matches!(
        cause,
        Cause::Melee | Cause::Projectile | Cause::Mob | Cause::Explosion
    );
    let mut damage = damage;
    // Nothing to soften, such as from a snowball.
    if cause == Cause::Void || damage <= 0.0 {
        return damage;
    }
    if blow && defence.blocking {
        damage = (damage + 1.0) * 0.5;
    }
    if blow {
        damage *= (25 - defence.armor.min(20)) as f32 / 25.0;
    }
    let resisted = rules.resistance_per_level * f32::from(defence.resistance);
    damage *= (1.0 - resisted).max(0.0);
    // Vanilla rolls between half the factor and all of it. This takes the
    // middle, so that the same blow does the same.
    let factor = defence.protection.min(25);
    let factor = factor.div_ceil(2) as f32 + (factor / 2) as f32 * 0.5;
    damage * (1.0 - factor.min(20.0) / 25.0)
}

/// Honours the hurt window: within it only the extra damage of a stronger hit
/// applies. Returns the damage that counts, and whether it was a fresh hit.
fn take(entry: &mut PlayerQueryItem, damage: f32, window: i64, tick: i64) -> Option<(f32, bool)> {
    let fresh = tick >= entry.player.hurt_until;
    let taken = if fresh {
        entry.player.hurt_until = tick + window;
        damage
    } else {
        damage - entry.player.last_damage
    };
    if taken <= 0.0 {
        // A blow without damage, such as a snowball, still pushes.
        return (fresh && damage == 0.0).then_some((0.0, true));
    }
    entry.player.last_damage = damage;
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
    mut effects: Query<&mut Effects>,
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
            .map(|(_, a)| (a.player.alive(), a.entity_id.get(), a.position.0));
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
        let certain = matches!(hurt.cause, Cause::Void | Cause::Operator);
        if !certain && tick < victim.player.protected_until {
            continue;
        }
        let taken = if hurt.cause == Cause::Void {
            Some((std::mem::take(&mut victim.player.health), true))
        } else if certain {
            let amount = hurt.amount.min(victim.player.health);
            victim.player.health -= amount;
            Some((amount, true))
        } else {
            take(&mut victim, hurt.amount, gameplay.combat.hurt_ticks, tick)
        };
        let Some((mut amount, fresh)) = taken else {
            continue;
        };
        if !certain {
            let team = &game.teams[seat.team].upgrades;
            let mut defence = defence(&victim.inventory, team.protection);
            let held = victim.held.slot();
            defence.blocking = victim.player.block_slot == Some(held)
                && items::is_sword(victim.inventory.slot(held).item);
            let mut effects = effects.get_mut(hurt.victim).ok();
            if let Some(effects) = &effects {
                defence.resistance = effects.level(StatusEffect::Resistance);
            }
            amount = reduce(&gameplay.combat, amount, hurt.cause, defence);
            // The golden hearts go first.
            if let Some(effects) = effects
                .as_mut()
                .filter(|effects| effects.absorption > 0.0 && amount > 0.0)
            {
                let absorbed = amount.min(effects.absorption);
                effects.absorption -= absorbed;
                amount -= absorbed;
            }
            amount = amount.min(victim.player.health);
            victim.player.health -= amount;
        }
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
        let melee = hurt.cause == Cause::Melee;
        let source = attacker.filter(|_| hurt.attacker != Some(hurt.victim));
        let source_id = VarInt(source.map_or(0, |(_, id, _)| id + 1));
        let source_type_id = registries
            .registry(ident!("damage_type"))
            .iter()
            .position(|kind| kind.name.as_str() == "minecraft:player_attack")
            .expect("player attack damage type exists");
        let packet = EntityDamageS2c {
            entity_id: VarInt(victim.entity_id.get()),
            source_type_id: VarInt(source_type_id as i32),
            source_cause_id: source_id,
            source_direct_id: source_id,
            source_pos: None,
        };
        let from = source.map_or(victim.position.0, |(_, _, from)| from);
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
        if let Some(Ok((_, mut entry))) =
            hurt.attacker.filter(|_| melee).map(|a| clients.get_mut(a))
        {
            entry.player.sprinting &= entry.player.sprint_renewed;
        }
    }
}

/// Health comes back by itself, as with a full stomach.
fn heal(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut players: Query<(&mut Client, &mut Player), Without<Despawned>>,
) {
    let interval = gameplay.healing.interval_ticks;
    if interval <= 0 || server.current_tick() % interval != 0 {
        return;
    }
    let max = gameplay.combat.health;
    for (mut client, mut player) in &mut players {
        if player.alive().is_some() && player.health < max {
            player.health = (player.health + gameplay.healing.amount).min(max);
            player::send_health(&mut client, player.health);
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_event::<Hurt>()
        .add_event::<Swing>()
        .add_systems(EventLoopUpdate, swings)
        .add_systems(
            Update,
            (
                inputs.in_set(GameSet::Input),
                melee.in_set(GameSet::Act),
                heal.in_set(GameSet::Simulate),
                damage.in_set(GameSet::Damage),
            ),
        );
}

#[cfg(test)]
mod tests;
