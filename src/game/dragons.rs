//! At sudden death a dragon flies for each team that is left, two with the
//! Dragon Buff. They circle the map, swoop at enemies of their team and tear
//! through blocks that players placed. A boss bar tells how long is left.

use valence::entity::ender_dragon::{EnderDragonEntityBundle, PhaseType};
use valence::entity::living::Health;
use valence::entity::HeadYaw;
use valence::prelude::*;
use valence::protocol::packets::play::boss_bar_s2c::{
    BossBarAction, BossBarColor, BossBarDivision, BossBarFlags,
};
use valence::protocol::packets::play::BossBarS2c;
use valence::protocol::WritePacket;

use super::combat::{Cause, Hurt};
use super::events;
use super::format;
use super::matches::{Match, MatchId, Phase};
use super::player::Player;
use super::signals::TimelineReached;
use super::GameSet;
use crate::config::{Gameplay, Say, Texts, TimelineStep};

/// The most dragons of one match: two for each of eight teams.
pub const LIMIT: usize = 16;
/// Blocks a tick.
const SPEED: f64 = 0.6;
/// How near a dragon hits, and how far it looks for someone to swoop at.
const BITE: f64 = 4.0;
const SIGHT: f64 = 45.0;
const DAMAGE: f32 = 10.0;
/// Ticks a dragon circles after a hit.
const REST: i64 = 100;
/// The most blocks one dragon breaks at a time, every ten ticks.
const TEAR: usize = 4;

#[derive(Component)]
pub struct Dragon {
    pub id: MatchId,
    pub team: usize,
    /// Where it is on its circle, in radians.
    angle: f64,
    radius: f64,
    height: f64,
    rest_until: i64,
}

/// When a dragon last hit a player, for the death message.
#[derive(Component, Clone, Copy)]
pub struct DragonStruck(pub i64);

fn summon(
    mut commands: Commands,
    mut reached: EventReader<TimelineReached>,
    matches: Query<&Match, Without<Despawned>>,
) {
    for event in reached.read() {
        if event.step != TimelineStep::SuddenDeath {
            continue;
        }
        let Ok(game) = matches.get(event.id) else {
            continue;
        };
        let spectator = DVec3::from(game.map.spectator_spawn);
        let living = game.teams.iter().enumerate().filter(|(_, t)| !t.eliminated);
        let flock = living.flat_map(|(team, state)| {
            std::iter::repeat_n(team, if state.upgrades.dragon_buff { 2 } else { 1 })
        });
        for (number, team) in flock.take(LIMIT).enumerate() {
            let angle = number as f64 * 0.9;
            let radius = 25.0 + (number % 4) as f64 * 8.0;
            let height = spectator.y + (number % 3) as f64 * 3.0;
            let position = DVec3::new(radius * angle.cos(), height, radius * angle.sin());
            commands.spawn((
                EnderDragonEntityBundle {
                    layer: EntityLayerId(event.id),
                    position: Position::new(position),
                    living_health: Health(200.0),
                    ender_dragon_phase_type: PhaseType(0),
                    ..Default::default()
                },
                Dragon {
                    id: event.id,
                    team,
                    angle,
                    radius,
                    height,
                    rest_until: 0,
                },
            ));
        }
    }
}

/// What flying changes of a dragon.
type Flyer<'a> = (
    &'a mut Dragon,
    &'a mut Position,
    &'a mut Look,
    &'a mut HeadYaw,
);

/// Moves each dragon towards its prey, or along its circle.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn fly(
    mut commands: Commands,
    server: Res<Server>,
    matches: Query<&Match, Without<Despawned>>,
    mut dragons: Query<Flyer, (Without<Despawned>, Without<Player>)>,
    players: Query<(Entity, &Player, &Position), Without<Despawned>>,
    mut hurts: EventWriter<Hurt>,
) {
    let tick = server.current_tick();
    for (mut dragon, mut position, mut look, mut head) in &mut dragons {
        if !matches.get(dragon.id).is_ok_and(Match::playing) {
            continue;
        }
        let at = position.0;
        let prey = (tick >= dragon.rest_until)
            .then(|| {
                players
                    .iter()
                    .filter(|(_, player, _)| {
                        player
                            .alive()
                            .is_some_and(|s| s.id == dragon.id && s.team != dragon.team)
                    })
                    .map(|(entity, _, to)| (entity, to.0, to.0.distance(at)))
                    .filter(|(.., distance)| *distance < SIGHT)
                    .min_by(|a, b| a.2.total_cmp(&b.2))
            })
            .flatten();
        let target = match prey {
            Some((_, to, _)) => to + DVec3::Y,
            None => {
                dragon.angle += SPEED / dragon.radius;
                let (sin, cos) = dragon.angle.sin_cos();
                DVec3::new(dragon.radius * cos, dragon.height, dragon.radius * sin)
            }
        };
        let step = (target - at).clamp_length_max(SPEED);
        position.0 = at + step;
        if step.x.abs() + step.z.abs() > 1e-6 {
            // The model looks backwards along its yaw.
            let yaw = (-step.x).atan2(step.z).to_degrees() as f32 + 180.0;
            look.yaw = yaw;
            head.0 = yaw;
        }
        if let Some((victim, to, _)) = prey.filter(|(_, to, _)| to.distance(position.0) <= BITE) {
            dragon.rest_until = tick + REST;
            let away = DVec3::new(to.x - at.x, 0.0, to.z - at.z).normalize_or_zero();
            commands.entity(victim).insert(DragonStruck(tick));
            hurts.send(Hurt {
                victim,
                attacker: None,
                cause: Cause::Mob,
                amount: DAMAGE,
                knockback: Some(away.as_vec3() * 12.0 + Vec3::Y * 8.0),
            });
        }
    }
}

/// Dragons tear out blocks that players put there, never the map's own.
fn tear(
    server: Res<Server>,
    dragons: Query<(&Dragon, &Position), Without<Despawned>>,
    mut matches: Query<(&mut Match, &mut ChunkLayer), Without<Despawned>>,
) {
    if server.current_tick() % 10 != 0 {
        return;
    }
    for (dragon, position) in &dragons {
        let Ok((mut game, mut chunks)) = matches.get_mut(dragon.id) else {
            continue;
        };
        if !game.playing() {
            continue;
        }
        let near: Vec<BlockPos> = game
            .placed
            .iter()
            .filter(|&&pos| crate::arena::center(pos).distance_squared(position.0) <= 16.0)
            .take(TEAR)
            .copied()
            .collect();
        for pos in near {
            game.placed.remove(&pos);
            chunks.set_block(pos, super::blocks::beneath(&game, pos));
        }
    }
}

/// The boss bar a client has: the match it is for and the seconds shown.
#[derive(Component, Default)]
struct Bar(Option<(Uuid, i64)>);

fn add_bars(mut commands: Commands, clients: Query<Entity, Added<Client>>) {
    for client in &clients {
        commands.entity(client).insert(Bar::default());
    }
}

/// Shows the time left during sudden death, on releases that have boss bars.
fn bars(
    server: Res<Server>,
    texts: Res<Texts>,
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    mut viewers: Query<(&mut Client, &VisibleChunkLayer, &mut Bar), Without<Despawned>>,
) {
    let tick = server.current_tick();
    let start = gameplay
        .timeline
        .events
        .iter()
        .find(|entry| entry.step == TimelineStep::SuddenDeath)
        .map(|entry| entry.at_seconds * 20);
    for (mut client, layer, mut bar) in &mut viewers {
        let shown = start.and_then(|start| {
            let Phase::Playing { started } = matches.get(layer.0).ok()?.phase else {
                return None;
            };
            let elapsed = tick - started;
            let left = events::until(&gameplay, TimelineStep::TimeUp, elapsed)?;
            let whole = left + elapsed - start;
            (elapsed >= start && whole > 0).then(|| {
                let id = Uuid::from_u128(u128::from(layer.0.to_bits()) | 0x00d1_2a60 << 80);
                (id, left, left as f32 / whole as f32)
            })
        });
        let title = |left| {
            let time = format::clock(left);
            let title = texts.say(Say::BossSuddenDeath, &[("time", &time)]);
            title.into_cow_text()
        };
        let old = bar.0;
        if let Some((id, _)) = old.filter(|(id, _)| shown.is_none_or(|(new, ..)| new != *id)) {
            client.write_packet(&BossBarS2c {
                id,
                action: BossBarAction::Remove,
            });
            bar.0 = None;
        }
        let Some((id, left, health)) = shown else {
            continue;
        };
        let seconds = (left + 19) / 20;
        match bar.0 {
            None => client.write_packet(&BossBarS2c {
                id,
                action: BossBarAction::Add {
                    title: title(left),
                    health,
                    color: BossBarColor::Purple,
                    division: BossBarDivision::NoDivision,
                    flags: BossBarFlags::new(),
                },
            }),
            Some((_, was)) if was != seconds => {
                client.write_packet(&BossBarS2c {
                    id,
                    action: BossBarAction::UpdateTitle(title(left)),
                });
                client.write_packet(&BossBarS2c {
                    id,
                    action: BossBarAction::UpdateHealth(health),
                });
            }
            Some(_) => {}
        }
        bar.0 = Some((id, seconds));
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (summon, fly, tear)
            .chain()
            .in_set(GameSet::Simulate)
            .after(events::EventSet),
    )
    .add_systems(
        Update,
        (add_bars, bars).chain().in_set(super::LookSet::Show),
    );
}

#[cfg(test)]
mod tests;
