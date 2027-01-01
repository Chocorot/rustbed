//! Arrows, fireballs, lit TNT and thrown pearls, eggs and snowballs: shooting
//! them, their flight by the vanilla rules, and what they do where they land.

use rand::Rng;
use valence::entity::arrow::ArrowEntityBundle;
use valence::entity::egg::EggEntityBundle;
use valence::entity::ender_pearl::EnderPearlEntityBundle;
use valence::entity::fireball::FireballEntityBundle;
use valence::entity::snowball::SnowballEntityBundle;
use valence::entity::tnt::{Fuse, TntEntityBundle};
use valence::entity::{entity, Velocity};
use valence::event_loop::PacketEvent;
use valence::math::Aabb;
use valence::prelude::*;
use valence::protocol::packets::play::player_action_c2s::PlayerAction;
use valence::protocol::packets::play::{
    BlockUpdateS2c, CooldownUpdateS2c, PlayerActionC2s, PlayerInteractBlockC2s,
    PlayerInteractItemC2s, UpdateSelectedSlotC2s,
};
use valence::protocol::{VarInt, WritePacket};

use super::blocks::{is_protected, is_replaceable};
use super::chests;
use super::combat::{self, Cause, Hurt};
use super::effects::Effects;
use super::explosions::{Blast, Blasts};
use super::matches::{Match, MatchId};
use super::motion::Trail;
use super::player::{self, Life, Player, PlayerQuery, PlayerQueryItem, Seat};
use super::signals::{ArrowHit, BlockPlaced, PlayerHurt, ProjectileLanded, ProjectileLaunched};
use super::{items, physics, GameSet};
use crate::config::{Gameplay, Projectiles};

/// Ticks in which a new projectile cannot hit the one who shot it.
const LEAVING: i64 = 5;
/// Nothing flies longer than this.
const LONGEST: i64 = 20 * 60;
/// How far a hit box reaches beyond the body of a player.
const MARGIN: f64 = 0.3;

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FlightSystems;

/// Anything that flies. Its `item` says which kind it is.
#[derive(Component, Clone)]
pub struct Flight {
    pub id: MatchId,
    pub owner: Entity,
    /// The team of the owner, who may leave while it flies.
    pub team: usize,
    /// An arrow, snowball, egg, ender pearl, fire charge or TNT.
    pub item: ItemKind,
    pub position: DVec3,
    /// Blocks per tick.
    pub velocity: DVec3,
    born: i64,
    /// An arrow in a block, which lies there to be picked up.
    pub stuck: Option<i64>,
    /// Where it started, which a bridge egg does not build close to.
    start: DVec3,
    /// The blocks a bridge egg has laid, and its wool.
    laid: u32,
    wool: BlockState,
    power: u8,
    punch: u8,
    flame: bool,
    critical: bool,
}

/// What a player holds ready.
#[derive(Component, Default)]
struct Hands {
    /// When the bow was drawn, and in which slot.
    drawing: Option<(i64, u16)>,
    fireball_ready: i64,
}

fn add_hands(mut commands: Commands, players: Query<Entity, Added<Player>>) {
    for entity in &players {
        commands.entity(entity).insert(Hands::default());
    }
}

/// How hard a bow drawn for this long shoots, from 0 to 1. `None` when it is
/// let go before it can.
pub fn charge(ticks: i64, full: i64) -> Option<f64> {
    let drawn = ticks.max(0) as f64 / full.max(1) as f64;
    let charge = ((drawn * drawn + drawn * 2.0) / 3.0).min(1.0);
    (charge >= 0.1).then_some(charge)
}

/// One tick of an arrow or a thrown thing in the air: it moves, then slows,
/// then drops.
pub fn fly(rules: &Projectiles, item: ItemKind, velocity: DVec3, wet: bool) -> DVec3 {
    let (gravity, drag) = match item {
        ItemKind::Arrow => (rules.gravity, if wet { 0.6 } else { rules.drag }),
        ItemKind::FireCharge => {
            let along = velocity.normalize_or_zero();
            return (velocity + along * rules.fireball_acceleration) * rules.fireball_drag;
        }
        _ => (
            rules.throw_gravity,
            if wet { 0.8 } else { rules.throw_drag },
        ),
    };
    velocity * drag - DVec3::Y * gravity
}

fn look(velocity: DVec3) -> Look {
    let flat = velocity.x.hypot(velocity.z);
    Look::new(
        velocity.x.atan2(velocity.z).to_degrees() as f32,
        velocity.y.atan2(flat).to_degrees() as f32,
    )
}

fn launch(commands: &mut Commands, flight: Flight, fuse: i64) {
    let position = Position::new(flight.position);
    let layer = EntityLayerId(flight.id);
    let speed = Velocity((flight.velocity * 20.0).as_vec3());
    let angle = look(flight.velocity);
    macro_rules! spawn {
        ($bundle:ident) => {
            commands.spawn((
                $bundle {
                    position,
                    layer,
                    velocity: speed,
                    look: angle,
                    ..Default::default()
                },
                flight,
            ))
        };
    }
    match flight.item {
        ItemKind::Arrow => spawn!(ArrowEntityBundle),
        ItemKind::Egg => spawn!(EggEntityBundle),
        ItemKind::EnderPearl => spawn!(EnderPearlEntityBundle),
        ItemKind::FireCharge => spawn!(FireballEntityBundle),
        ItemKind::Tnt => commands.spawn((
            TntEntityBundle {
                position,
                layer,
                velocity: speed,
                tnt_fuse: Fuse(fuse.clamp(0, i32::MAX.into()) as i32),
                ..Default::default()
            },
            flight,
        )),
        _ => spawn!(SnowballEntityBundle),
    };
}

#[derive(bevy_ecs::system::SystemParam)]
struct Shooting<'w, 's> {
    commands: Commands<'w, 's>,
    server: Res<'w, Server>,
    gameplay: Res<'w, Gameplay>,
    matches: Query<'w, 's, (&'static mut Match, &'static ChunkLayer), Without<Despawned>>,
    flying: Query<'w, 's, &'static Flight>,
    launched: EventWriter<'w, ProjectileLaunched>,
}

impl Shooting<'_, '_> {
    fn crowded(&self, owner: Entity) -> bool {
        let own = self.flying.iter().filter(|flight| flight.owner == owner);
        own.count() >= self.gameplay.projectiles.max_per_player
    }

    /// Sends something off from a player, who gives up their spawn protection.
    fn shoot(&mut self, entry: &mut PlayerQueryItem, item: ItemKind, speed: f64, with: Flight) {
        let tick = self.server.current_tick();
        let eye = physics::eye(entry.position.0, entry.entity_flags.sneaking());
        let position = eye - DVec3::Y * 0.1;
        let velocity = entry.look.vec().as_dvec3().normalize_or_zero() * speed;
        if !velocity.is_finite() || !position.is_finite() {
            return;
        }
        entry.player.protected_until = entry.player.protected_until.min(tick);
        let flight = Flight {
            item,
            position,
            velocity,
            start: entry.position.0,
            born: tick,
            owner: entry.entity,
            ..with
        };
        self.launched.send(ProjectileLaunched {
            id: flight.id,
            owner: flight.owner,
            item,
            position,
        });
        launch(&mut self.commands, flight, 0);
    }

    fn blank(&self, Seat { id, team }: Seat, wool: BlockState) -> Flight {
        Flight {
            id,
            owner: Entity::PLACEHOLDER,
            team,
            item: ItemKind::Arrow,
            position: DVec3::ZERO,
            velocity: DVec3::ZERO,
            born: 0,
            stuck: None,
            start: DVec3::ZERO,
            laid: 0,
            wool,
            power: 0,
            punch: 0,
            flame: false,
            critical: false,
        }
    }

    /// The seat of a player who can shoot, and their team's wool.
    fn playing(&self, player: &Player) -> Option<(Seat, BlockState)> {
        let seat = player.alive()?;
        let (game, _) = self.matches.get(seat.id).ok()?;
        game.playing()
            .then(|| (seat, game.base(seat.team).wool().1))
    }

    /// Uses the item in a hand: draws a bow, throws, or launches a fireball.
    fn use_item(&mut self, entry: &mut PlayerQueryItem, hands: &mut Hands, hand: Hand) {
        let Some((seat, wool)) = self.playing(&entry.player) else {
            return;
        };
        let slot = if hand == Hand::Main {
            entry.held.slot()
        } else {
            items::OFF_HAND
        };
        let stack = entry.inventory.slot(slot);
        let (item, count) = (stack.item, stack.count);
        if stack.is_empty() {
            return;
        }
        let tick = self.server.current_tick();
        match item {
            ItemKind::Bow => {
                let arrows = items::balance(&entry.inventory, ItemKind::Arrow);
                if arrows > 0 && hands.drawing.is_none() {
                    hands.drawing = Some((tick, slot));
                    entry.flags.set_using_item(true);
                    entry.flags.set_off_hand_active(hand == Hand::Off);
                }
                return;
            }
            ItemKind::Snowball | ItemKind::Egg | ItemKind::EnderPearl => {}
            ItemKind::FireCharge => {
                if tick < hands.fireball_ready {
                    entry.inventory.changed |= 1 << slot;
                    return;
                }
            }
            _ => return,
        }
        if self.crowded(entry.entity) {
            entry.inventory.changed |= 1 << slot;
            return;
        }
        let rules = &self.gameplay.projectiles;
        let speed = if item == ItemKind::FireCharge {
            let wait = rules.fireball_cooldown_ticks.max(1);
            hands.fireball_ready = tick + wait;
            entry.client.write_packet(&CooldownUpdateS2c {
                item_id: item,
                cooldown_ticks: VarInt(wait.min(i32::MAX.into()) as i32),
            });
            rules.fireball_speed
        } else {
            rules.throw_speed
        };
        if count <= 1 {
            entry.inventory.set_slot(slot, ItemStack::EMPTY);
        } else {
            entry.inventory.set_slot_amount(slot, count - 1);
        }
        let blank = self.blank(seat, wool);
        self.shoot(entry, item, speed, blank);
    }

    /// Lets go of a drawn bow.
    fn release(&mut self, entry: &mut PlayerQueryItem, hands: &mut Hands) {
        let Some((since, slot)) = hands.drawing.take() else {
            return;
        };
        entry.flags.set_using_item(false);
        let Some((seat, wool)) = self.playing(&entry.player) else {
            return;
        };
        let bow = entry.inventory.slot(slot);
        let ticks = self.server.current_tick() - since;
        let full = self.gameplay.projectiles.bow_full_ticks;
        let Some(charge) = charge(ticks, full).filter(|_| bow.item == ItemKind::Bow) else {
            return;
        };
        let level = |name| items::enchantment(bow, name).clamp(0, 10) as u8;
        let flight = Flight {
            power: level("power"),
            punch: level("punch"),
            flame: level("flame") > 0,
            critical: charge >= 1.0,
            ..self.blank(seat, wool)
        };
        if self.crowded(entry.entity) || items::balance(&entry.inventory, ItemKind::Arrow) == 0 {
            return;
        }
        items::spend(&mut entry.inventory, ItemKind::Arrow, 1);
        let speed = self.gameplay.projectiles.arrow_speed * charge;
        self.shoot(entry, ItemKind::Arrow, speed, flight);
    }

    /// Whether a click on this block opens a chest instead of using the item.
    fn opens_chest(&self, entry: &PlayerQueryItem, pos: BlockPos) -> bool {
        let layer = self.matches.get(entry.layer.0).ok().map(|(_, layer)| layer);
        let empty_hand = entry.inventory.slot(entry.held.slot()).is_empty();
        let sneaking = entry.entity_flags.sneaking();
        layer
            .and_then(|layer| layer.block(pos))
            .is_some_and(|block| chests::opens(block.state, sneaking, empty_hand))
    }

    /// TNT placed against a block is lit at once. The client has shown a block,
    /// which is taken back.
    fn light(&mut self, entry: &mut PlayerQueryItem, packet: &PlayerInteractBlockC2s) {
        let slot = if packet.hand == Hand::Main {
            entry.held.slot()
        } else {
            items::OFF_HAND
        };
        let stack = entry.inventory.slot(slot);
        let (item, count) = (stack.item, stack.count);
        if stack.is_empty() || !matches!(item, ItemKind::Tnt | ItemKind::FireCharge) {
            return;
        }
        let Some((seat, wool)) = self.playing(&entry.player) else {
            return;
        };
        let id = seat.id;
        let pos = packet.position.get_in_direction(packet.face);
        let eye = physics::eye(entry.position.0, entry.entity_flags.sneaking());
        let tick = self.server.current_tick();
        let allowed = !self.crowded(entry.entity);
        let Ok((game, layer)) = self.matches.get(id) else {
            return;
        };
        let state = |pos| {
            layer
                .block(pos)
                .map_or(BlockState::AIR, |block| block.state)
        };
        for position in [packet.position, pos] {
            entry.client.write_packet(&BlockUpdateS2c {
                position,
                block_id: state(position),
            });
        }
        if item != ItemKind::Tnt {
            return;
        }
        let middle = crate::arena::center(pos);
        let reach = self.gameplay.combat.block_reach;
        if !allowed
            || is_protected(game, pos)
            || !is_replaceable(state(pos))
            || state(packet.position).is_air()
            || eye.distance_squared(middle) > reach * reach
        {
            entry.inventory.changed |= 1 << slot;
            return;
        }
        if count <= 1 {
            entry.inventory.set_slot(slot, ItemStack::EMPTY);
        } else {
            entry.inventory.set_slot_amount(slot, count - 1);
        }
        entry.player.protected_until = entry.player.protected_until.min(tick);
        // It hops a little to one side, as in vanilla.
        let angle = rand::thread_rng().gen_range(0.0..std::f64::consts::TAU);
        let position = DVec3::new(middle.x, f64::from(pos.y), middle.z);
        let flight = Flight {
            item,
            position,
            velocity: DVec3::new(-angle.sin() * 0.02, 0.2, -angle.cos() * 0.02),
            born: tick,
            owner: entry.entity,
            ..self.blank(seat, wool)
        };
        self.launched.send(ProjectileLaunched {
            id,
            owner: entry.entity,
            item,
            position,
        });
        launch(
            &mut self.commands,
            flight,
            self.gameplay.projectiles.tnt_fuse_ticks,
        );
    }
}

/// Turns right clicks and releases into shots.
fn shoot(
    mut shooting: Shooting,
    mut packets: EventReader<PacketEvent>,
    mut clients: Query<(PlayerQuery, &mut Hands), Without<Despawned>>,
) {
    // A bow that was drawn at death is not drawn in the next life.
    for (entry, mut hands) in &mut clients {
        if entry.player.life != Life::Alive && hands.drawing.is_some() {
            hands.drawing = None;
        }
    }
    for event in packets.read() {
        let Ok((mut entry, mut hands)) = clients.get_mut(event.client) else {
            continue;
        };
        if let Some(packet) = event.decode::<PlayerInteractItemC2s>() {
            shooting.use_item(&mut entry, &mut hands, packet.hand);
        } else if let Some(packet) = event.decode::<PlayerInteractBlockC2s>() {
            if shooting.opens_chest(&entry, packet.position) {
                continue;
            }
            // Clients use a fire charge on a block instead of in the air.
            shooting.light(&mut entry, &packet);
            let slot = entry.held.slot();
            if packet.hand == Hand::Main && entry.inventory.slot(slot).item == ItemKind::FireCharge
            {
                shooting.use_item(&mut entry, &mut hands, Hand::Main);
            }
        } else if event
            .decode::<PlayerActionC2s>()
            .is_some_and(|packet| packet.action == PlayerAction::ReleaseUseItem)
        {
            shooting.release(&mut entry, &mut hands);
        } else if event.decode::<UpdateSelectedSlotC2s>().is_some()
            && hands.drawing.take().is_some()
        {
            entry.flags.set_using_item(false);
        }
    }
}

/// A player as a target.
struct Target {
    entity: Entity,
    id: MatchId,
    team: usize,
    body: Aabb,
}

/// Where on this tick's way something first meets a player it may hit, and whom.
fn meets(targets: &[Target], flight: &Flight, end: DVec3, age: i64) -> Option<(f64, Entity)> {
    targets
        .iter()
        .filter(|target| {
            target.id == flight.id
                && (target.entity != flight.owner || age > LEAVING)
                && (target.entity == flight.owner || target.team != flight.team)
        })
        .filter_map(|target| {
            let min = target.body.min() - DVec3::splat(MARGIN);
            let max = target.body.max() + DVec3::splat(MARGIN);
            Some((
                physics::enters(flight.position, end, min, max)?,
                target.entity,
            ))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Whether a player's box at these feet is clear of all blocks.
pub fn fits(world: &impl physics::Solids, feet: DVec3) -> bool {
    let body = physics::body(feet, false);
    let (min, max) = (body.min() + 1e-6, body.max() - 1e-6);
    let (low, high) = (physics::cell(min), physics::cell(max));
    (low.x..=high.x).all(|x| {
        (low.y - 1..=high.y).all(|y| {
            (low.z..=high.z).all(|z| {
                let pos = BlockPos::new(x, y, z);
                let corner = DVec3::new(x.into(), y.into(), z.into());
                world.state(pos).is_none_or(|state| {
                    !state.collision_shapes().any(|shape| {
                        min.cmplt(corner + shape.max()).all()
                            && max.cmpgt(corner + shape.min()).all()
                    })
                })
            })
        })
    })
}

/// Where a pearl that hit at `point`, flying along `velocity`, puts its owner:
/// the nearest place to it where they fit, on the side it came from.
pub fn landing(world: &impl physics::Solids, point: DVec3, velocity: DVec3) -> Option<DVec3> {
    let back = velocity.normalize_or_zero() * -1.0;
    let before = point + back * 0.1;
    let lifts = [0.0, 0.5, 1.0, -0.5, -1.0, -1.8];
    (0..=8)
        .map(|step| point + back * (f64::from(step) * 0.4))
        .flat_map(|at| {
            let middle = DVec3::new(at.x.floor() + 0.5, at.y, at.z.floor() + 0.5);
            lifts
                .into_iter()
                .flat_map(move |lift| [at + DVec3::Y * lift, middle + DVec3::Y * lift])
        })
        .find(|&feet| {
            let middle = feet + DVec3::Y * 0.9;
            fits(world, feet) && physics::raycast(world, before, middle).is_none()
        })
}

/// Lays the bridge of an egg along the way it flew this tick.
fn bridge(
    game: &mut Match,
    layer: &mut ChunkLayer,
    flight: &mut Flight,
    end: DVec3,
    targets: &[Target],
    most: u32,
) -> Vec<BlockPos> {
    let mut placed = Vec::new();
    let way = end - flight.position;
    // Two blocks wide, the second beside the way it goes.
    let beside = if way.x.abs() > way.z.abs() {
        BlockPos::new(0, 0, 1)
    } else {
        BlockPos::new(1, 0, 0)
    };
    let steps = (way.length() * 2.0).ceil().clamp(1.0, 16.0) as i32;
    for step in 0..=steps {
        let point = flight.position + way * (f64::from(step) / f64::from(steps));
        if (point - flight.start).with_y(0.0).length() < 2.0 {
            continue;
        }
        let under = physics::cell(point - DVec3::Y * 2.0);
        let next = BlockPos::new(under.x + beside.x, under.y, under.z + beside.z);
        for pos in [under, next] {
            let corner = DVec3::new(pos.x.into(), pos.y.into(), pos.z.into());
            let occupied = targets.iter().any(|target| {
                target.id == flight.id
                    && target.body.min().cmplt(corner + DVec3::ONE).all()
                    && target.body.max().cmpgt(corner).all()
            });
            let free = layer.block(pos).is_some_and(|b| is_replaceable(b.state));
            if flight.laid < most && free && !occupied && !is_protected(game, pos) {
                game.set_block(layer, pos, flight.wool);
                game.placed.insert(pos);
                flight.laid += 1;
                placed.push(pos);
            }
        }
    }
    placed
}

#[derive(bevy_ecs::system::SystemParam)]
struct Landing<'w> {
    hurts: EventWriter<'w, Hurt>,
    landed: EventWriter<'w, ProjectileLanded>,
    placed: EventWriter<'w, BlockPlaced>,
    blasts: ResMut<'w, Blasts>,
}

type Flying<'a> = (
    Entity,
    &'a mut Flight,
    &'a mut Position,
    &'a mut Velocity,
    &'a mut Look,
    &'a mut entity::NoGravity,
);

/// Moves everything that flies, and does what it does where it meets something.
fn flight(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut matches: Query<(&mut Match, &mut ChunkLayer), Without<Despawned>>,
    mut players: Targets,
    mut flying: Query<Flying, (Without<Despawned>, Without<Client>)>,
    mut landing_events: Landing,
) {
    if flying.is_empty() {
        return;
    }
    let tick = server.current_tick();
    let rules = &gameplay.projectiles;
    let targets: Vec<_> = players
        .iter()
        .filter_map(|(entry, ..)| {
            let seat = entry.player.alive()?;
            Some(Target {
                entity: entry.entity,
                id: seat.id,
                team: seat.team,
                body: physics::body(entry.position.0, entry.entity_flags.sneaking()),
            })
        })
        .collect();
    for (entity, mut flight, mut position, mut velocity, mut angle, mut floating) in &mut flying {
        let age = tick - flight.born;
        let Ok((mut game, mut layer)) = matches.get_mut(flight.id) else {
            commands.entity(entity).insert(Despawned);
            continue;
        };
        let lost = flight.position.y < game.map.void_height
            || flight.position.y > 512.0
            || !flight.position.is_finite()
            || age > LONGEST.max(rules.arrow_lifetime_ticks);
        if !game.playing() || lost {
            commands.entity(entity).insert(Despawned);
            continue;
        }

        if let Some(since) = flight.stuck {
            // Its block may have been broken, and anyone may take it.
            let tip = flight.position + flight.velocity * 0.1;
            let loose = tick % 10 == 0
                && !physics::solid_at(
                    layer
                        .block(physics::cell(tip))
                        .map_or(BlockState::AIR, |b| b.state),
                    tip,
                );
            if tick - since >= rules.arrow_lifetime_ticks || loose {
                commands.entity(entity).insert(Despawned);
            } else if tick - since >= 10 {
                for (mut entry, ..) in &mut players {
                    let near = entry.position.0 + DVec3::Y * 0.5;
                    if entry.player.alive().is_some_and(|s| s.id == flight.id)
                        && near.distance_squared(flight.position) <= 2.25
                        && items::store(&mut entry.inventory, ItemKind::Arrow, 1) == 0
                    {
                        commands.entity(entity).insert(Despawned);
                        break;
                    }
                }
            }
            continue;
        }

        if flight.item == ItemKind::Tnt {
            if age >= rules.tnt_fuse_ticks {
                commands.entity(entity).insert(Despawned);
                landing_events.blasts.0.push_back(Blast {
                    id: flight.id,
                    owner: Some(flight.owner),
                    team: Some(flight.team),
                    position: flight.position + DVec3::Y * 0.06,
                    item: flight.item,
                });
                continue;
            }
            let speed = flight.velocity - DVec3::Y * rules.item_gravity;
            let corner = flight.position - DVec3::new(0.49, 0.0, 0.49);
            let body = Aabb::new(corner, corner + DVec3::splat(0.98));
            let motion = physics::collide(&*layer, body, speed);
            flight.position += motion.offset;
            let mut next = speed;
            for axis in 0..3 {
                if motion.hit[axis] {
                    next[axis] = 0.0;
                }
            }
            next *= rules.item_drag;
            if motion.hit[1] && speed.y < 0.0 {
                next.x *= 0.7;
                next.z *= 0.7;
                next.y = if speed.y < -0.1 { -speed.y * 0.5 } else { 0.0 };
            }
            flight.velocity = next;
            if motion.hit != [false; 3] && motion.offset.length_squared() > 1e-6 {
                velocity.0 = (next * 20.0).as_vec3();
                position.0 = flight.position;
            } else if age % 10 == 0 {
                position.0 = flight.position;
            }
            continue;
        }

        let fireball = flight.item == ItemKind::FireCharge;
        if fireball && age >= rules.fireball_lifetime_ticks {
            commands.entity(entity).insert(Despawned);
            continue;
        }
        let end = flight.position + flight.velocity;
        let block = physics::raycast(&*layer, flight.position, end);
        let player = meets(&targets, &flight, end, age)
            .filter(|(at, _)| block.is_none_or(|(wall, _)| *at <= wall));
        let stop = player.map(|p| p.0).or(block.map(|b| b.0));
        let reached = stop.map_or(end, |at| flight.position.lerp(end, at));

        if flight.item == ItemKind::Egg {
            let most = rules.egg_blocks;
            let id = flight.id;
            let wool = flight.wool;
            for pos in bridge(&mut game, &mut layer, &mut flight, reached, &targets, most) {
                landing_events.placed.send(BlockPlaced {
                    id,
                    player: flight.owner,
                    pos,
                    block: wool,
                });
            }
        }

        let Some(_) = stop else {
            let wet = physics::in_water(&*layer, end);
            flight.position = end;
            flight.velocity = fly(rules, flight.item, flight.velocity, wet);
            // A fireball speeds up, so its client is kept right every tick.
            if fireball || age % 5 == 0 {
                position.0 = flight.position;
                *angle = look(flight.velocity);
            }
            continue;
        };

        let hit = player.map(|(_, victim)| victim);
        landing_events.landed.send(ProjectileLanded {
            id: flight.id,
            owner: flight.owner,
            item: flight.item,
            position: reached,
            hit,
        });
        if fireball {
            commands.entity(entity).insert(Despawned);
            // In front of the block, whose face would hide it from everyone.
            let back = flight.velocity.normalize_or_zero() * 0.06;
            landing_events.blasts.0.push_back(Blast {
                id: flight.id,
                owner: Some(flight.owner),
                team: Some(flight.team),
                position: reached - back,
                item: flight.item,
            });
            continue;
        }
        if let Some(victim) = hit {
            strike(
                &mut players,
                &mut landing_events.hurts,
                &flight,
                victim,
                &gameplay,
                tick,
            );
        }
        if flight.item == ItemKind::EnderPearl {
            pearl(
                &mut players,
                &mut landing_events.hurts,
                &layer,
                &flight,
                reached,
                rules.pearl_damage,
            );
        }
        if flight.item == ItemKind::Arrow && hit.is_none() {
            // It stays in the block, a little inside its face.
            flight.position = reached - flight.velocity.normalize_or_zero() * 0.05;
            flight.velocity = flight.velocity.normalize_or_zero();
            flight.stuck = Some(tick);
            position.0 = flight.position;
            velocity.0 = Vec3::ZERO;
            floating.0 = true;
        } else {
            commands.entity(entity).insert(Despawned);
        }
    }
}

type Targets<'w, 's> =
    Query<'w, 's, (PlayerQuery, &'static Trail, Option<&'static mut Effects>), Without<Despawned>>;

/// Puts the thrower of a pearl where it came down.
fn pearl(
    players: &mut Targets,
    hurts: &mut EventWriter<Hurt>,
    layer: &ChunkLayer,
    flight: &Flight,
    point: DVec3,
    damage: f32,
) {
    let Ok((mut entry, ..)) = players.get_mut(flight.owner) else {
        return;
    };
    if entry.player.alive().is_none_or(|seat| seat.id != flight.id) {
        return;
    }
    let Some(feet) = landing(layer, point, flight.velocity) else {
        return;
    };
    player::teleport(&mut entry, feet.to_array());
    hurts.send(Hurt {
        victim: flight.owner,
        attacker: None,
        cause: Cause::Fall,
        amount: damage,
        knockback: None,
    });
}

/// An arrow, snowball, egg or pearl hits a player: the knockback of any hit,
/// with Punch on top, and for an arrow damage by its speed.
fn strike(
    players: &mut Targets,
    hurts: &mut EventWriter<Hurt>,
    flight: &Flight,
    victim: Entity,
    gameplay: &Gameplay,
    tick: i64,
) {
    let from = players
        .get(flight.owner)
        .map_or(flight.start, |p| p.0.position.0);
    let Ok((entry, trail, effects)) = players.get_mut(victim) else {
        return;
    };
    if tick < entry.player.protected_until {
        return;
    }
    let rules = &gameplay.combat;
    let away = entry.position.0 - from;
    let mut knockback = combat::knockback(rules, trail.velocity(), away, 0.0, 0);
    let mut damage = 0.0;
    if flight.item == ItemKind::Arrow {
        let shots = &gameplay.projectiles;
        // Power makes the arrow stronger, which its speed then multiplies.
        let power = match flight.power {
            0 => 0.0,
            level => f32::from(level) * 0.5 + 0.5,
        };
        damage = (flight.velocity.length() as f32 * (shots.arrow_damage + power)).ceil();
        if flight.critical {
            let most = (damage / 2.0) as u32 + 2;
            damage += rand::thread_rng().gen_range(0..most) as f32;
        }
        let along = flight.velocity.with_y(0.0).normalize_or_zero().as_vec3();
        if flight.punch > 0 {
            knockback += along * rules.punch_knockback * f32::from(flight.punch);
            knockback.y += rules.punch_knockback_up;
        }
        if let Some(mut effects) = effects.filter(|_| flight.flame) {
            effects.burning = Some((tick + 100, Some(flight.owner)));
        }
    }
    hurts.send(Hurt {
        victim,
        attacker: Some(flight.owner),
        cause: Cause::Projectile,
        amount: damage,
        knockback: Some(knockback),
    });
}

/// Says what health an arrow left its target with.
fn arrow_hits(
    mut hurts: EventReader<PlayerHurt>,
    players: Query<&Player>,
    mut hits: EventWriter<ArrowHit>,
) {
    for hurt in hurts.read() {
        let (Cause::Projectile, Some(shooter)) = (hurt.cause, hurt.attacker) else {
            continue;
        };
        if hurt.amount <= 0.0 {
            continue;
        }
        let health = players.get(hurt.victim).map_or(0.0, |player| player.health);
        hits.send(ArrowHit {
            id: hurt.id,
            shooter,
            victim: hurt.victim,
            health: if hurt.lethal { 0.0 } else { health },
        });
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, add_hands.in_set(GameSet::Input))
        .add_systems(Update, shoot.in_set(GameSet::Act))
        .add_systems(
            Update,
            flight.in_set(FlightSystems).in_set(GameSet::Simulate),
        )
        .add_systems(Update, arrow_hits.in_set(GameSet::Lifecycle));
}

#[cfg(test)]
mod tests;
