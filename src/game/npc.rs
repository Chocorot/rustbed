//! The guides in the lobby and the keepers at each base: characters that look
//! like players, with floating text above them.
//!
//! # Their skins
//!
//! A client shows a skin it is sent only if Mojang signed it, so these are sent
//! none. A client then picks one of the game's own default skins by the ID of
//! the character, so the ID chooses the skin: Steve or Alex until 1.19.2, and
//! one of eighteen since 1.19.3.

use std::collections::HashMap;

use valence::entity::player::{PlayerEntityBundle, PlayerModelParts};
use valence::entity::{EntityId, HeadYaw};
use valence::prelude::*;
use valence::protocol::packets::play::{EntityAnimationS2c, EntitySetHeadYawS2c, RotateS2c};
use valence::protocol::{ByteAngle, VarInt, WritePacket};

use super::hologram::{self, Hologram};
use super::matches::Match;
use super::player::Player;
use super::queue::JoinQueue;
use super::shop::OpenShop;
use super::signals::MatchCreated;
use super::{GameSet, Layers};
use crate::arena::{self, Mode};

/// Where the lobby guides stand.
pub fn guide_spot(mode: Mode) -> BlockPos {
    BlockPos::new((mode.index() as i32 - 2) * 4, arena::FLOOR + 1, -3)
}

/// How near a player must be for a character to look at them.
const SIGHT: f64 = 6.0;

#[derive(Clone, Copy)]
pub enum Kind {
    Queue(Mode),
    Shop { team: usize, upgrades: bool },
}

#[derive(Component, Clone, Copy)]
pub struct Npc {
    pub kind: Kind,
    number: u32,
    /// Where it faces with nobody to look at.
    yaw: f32,
}

impl Npc {
    /// The name in the hidden tab entry and in the team that hides it.
    pub fn profile_name(&self) -> String {
        format!("§8npc{}", self.number)
    }
}

/// An ID that shows the given default skin. Clients take the skin from the
/// sum of its four words, so three say which character this is and the fourth
/// makes the sum come out.
pub fn skin_uuid(number: u32, skin: u32) -> Uuid {
    let words = [0x4e50_4300, number, 0x2000_8000];
    let last = words.iter().fold(skin, |sum, word| sum ^ word);
    let all = words.into_iter().chain([last]);
    Uuid::from_u128(all.fold(0, |id, word| id << 32 | u128::from(word)))
}

#[derive(Resource, Default)]
struct Numbers(u32);

fn spawn(
    commands: &mut Commands,
    numbers: &mut Numbers,
    layer: Entity,
    pos: BlockPos,
    yaw: f32,
    kind: Kind,
) {
    numbers.0 += 1;
    // Sunny, Noor and Ari on new releases; Steve or Alex on old ones.
    let (skin, lines) = match kind {
        Kind::Shop {
            upgrades: false, ..
        } => (16, vec!["§e§lITEM SHOP".into(), "§7RIGHT CLICK".into()]),
        Kind::Shop { upgrades: true, .. } => {
            (5, vec!["§b§lTEAM UPGRADES".into(), "§7RIGHT CLICK".into()])
        }
        Kind::Queue(mode) => (10 + 2 * mode.index() as u32 % 8, guide_lines(mode, 0)),
    };
    let feet = arena::feet(pos);
    commands.spawn((
        PlayerEntityBundle {
            uuid: UniqueId(skin_uuid(numbers.0, skin)),
            layer: EntityLayerId(layer),
            position: Position::new(feet),
            look: Look::new(yaw, 0.0),
            head_yaw: HeadYaw(yaw),
            // All the outer layers of the skin.
            player_player_model_parts: PlayerModelParts(127),
            ..Default::default()
        },
        Npc {
            kind,
            number: numbers.0,
            yaw,
        },
    ));
    let sign = hologram::spawn(commands, layer, feet + DVec3::Y * 2.0, lines);
    if let Kind::Queue(mode) = kind {
        commands.entity(sign).insert(GuideSign(mode));
    }
}

/// The text over a lobby guide, which counts the players of its mode.
#[derive(Component)]
struct GuideSign(Mode);

fn guide_lines(mode: Mode, playing: usize) -> Vec<String> {
    vec![
        "§e§lCLICK TO PLAY".into(),
        format!("§bBed Wars {}", mode.name()),
        format!("§e{playing} Players"),
    ]
}

fn counts(
    server: Res<Server>,
    matches: Query<&Match, Without<Despawned>>,
    mut signs: Query<(&GuideSign, &mut Hologram)>,
) {
    if server.current_tick() % 10 != 0 {
        return;
    }
    for (guide, mut sign) in &mut signs {
        let playing = matches
            .iter()
            .filter(|game| game.mode == guide.0)
            .map(|game| game.roster.len())
            .sum();
        let lines = guide_lines(guide.0, playing);
        if sign.lines != lines {
            sign.lines = lines;
        }
    }
}

fn lobby(mut commands: Commands, mut numbers: ResMut<Numbers>, layers: Res<Layers>) {
    for mode in Mode::ALL {
        let kind = Kind::Queue(mode);
        // Facing where players arrive.
        spawn(
            &mut commands,
            &mut numbers,
            layers.lobby,
            guide_spot(mode),
            0.0,
            kind,
        );
    }
}

fn keepers(
    mut commands: Commands,
    mut numbers: ResMut<Numbers>,
    mut created: EventReader<MatchCreated>,
    matches: Query<&Match>,
) {
    for event in created.read() {
        let Ok(game) = matches.get(event.id) else {
            continue;
        };
        for base in &game.map.bases {
            for upgrades in [false, true] {
                let pos = base.keeper(upgrades);
                let toward = DVec3::from_array(base.spawn) - arena::feet(pos);
                let yaw = (-toward.x).atan2(toward.z).to_degrees() as f32;
                let kind = Kind::Shop {
                    team: base.index,
                    upgrades,
                };
                spawn(&mut commands, &mut numbers, event.id, pos, yaw, kind);
            }
        }
    }
}

/// A right click on a guide or keeper.
#[allow(clippy::too_many_arguments)] // A system asks for all that it uses.
fn interact(
    mut events: EventReader<InteractEntityEvent>,
    npcs: Query<(&Npc, &Position, &EntityLayerId, &EntityId), Without<Despawned>>,
    players: Query<(&Player, &Position, &EntityLayerId), Without<Despawned>>,
    mut viewers: Query<(&mut Client, &EntityLayerId), Without<Despawned>>,
    mut queue: EventWriter<JoinQueue>,
    mut shop: EventWriter<OpenShop>,
) {
    for event in events.read() {
        if !matches!(event.interact, EntityInteraction::Interact(Hand::Main)) {
            continue;
        }
        let Ok((npc, position, layer, id)) = npcs.get(event.entity) else {
            continue;
        };
        let Ok((player, from, world)) = players.get(event.client) else {
            continue;
        };
        if world.0 != layer.0 || from.0.distance_squared(position.0) > 16.0 {
            continue;
        }
        // It swings its arm for everyone who can see it.
        for (mut client, seen) in &mut viewers {
            if seen.0 == layer.0 {
                client.write_packet(&EntityAnimationS2c {
                    entity_id: VarInt(id.get()),
                    animation: 0,
                });
            }
        }
        match npc.kind {
            Kind::Queue(mode) => {
                queue.send(JoinQueue {
                    player: event.client,
                    mode,
                    map: None,
                });
            }
            Kind::Shop { team, upgrades } => {
                if player.team == Some(team) {
                    shop.send(OpenShop {
                        player: event.client,
                        upgrades,
                    });
                }
            }
        }
    }
}

/// Which way each character looks for one viewer.
#[derive(Component, Default)]
struct Gaze {
    layer: Option<Entity>,
    /// Ticks to wait after a change of world, until the client has it.
    wait: u8,
    seen: HashMap<Entity, (u8, u8)>,
}

fn add_gaze(mut commands: Commands, players: Query<Entity, Added<Player>>) {
    for player in &players {
        commands.entity(player).insert(Gaze::default());
    }
}

fn byte(degrees: f32) -> u8 {
    (degrees.rem_euclid(360.0) / 360.0 * 256.0) as u8
}

/// Turns characters towards a viewer who is near, for that viewer only.
fn look(
    server: Res<Server>,
    npcs: Query<(Entity, &Npc, &Position, &EntityLayerId, &EntityId), Without<Despawned>>,
    mut viewers: Query<(&mut Client, &Position, &EntityLayerId, &mut Gaze), Without<Despawned>>,
) {
    if server.current_tick() % 3 != 0 {
        return;
    }
    let mut worlds: HashMap<Entity, Vec<_>> = HashMap::new();
    for (entity, npc, position, layer, id) in &npcs {
        worlds
            .entry(layer.0)
            .or_default()
            .push((entity, npc.yaw, position.0, id.get()));
    }
    for (mut client, from, layer, mut gaze) in &mut viewers {
        if gaze.layer != Some(layer.0) {
            gaze.layer = Some(layer.0);
            gaze.wait = 2;
            gaze.seen.clear();
        }
        if gaze.wait > 0 {
            gaze.wait -= 1;
            continue;
        }
        for &(entity, rest, position, id) in worlds.get(&layer.0).into_iter().flatten() {
            let toward = from.0 - position;
            let turned = if toward.length_squared() <= SIGHT * SIGHT {
                let flat = toward.x.hypot(toward.z);
                let yaw = (-toward.x).atan2(toward.z).to_degrees() as f32;
                let pitch = (-toward.y.atan2(flat)).to_degrees() as f32;
                (byte(yaw), byte(pitch))
            } else {
                (byte(rest), 0)
            };
            let before = gaze.seen.get(&entity).copied().unwrap_or((byte(rest), 0));
            if before == turned {
                continue;
            }
            gaze.seen.insert(entity, turned);
            let yaw = ByteAngle(turned.0);
            client.write_packet(&RotateS2c {
                entity_id: VarInt(id),
                yaw,
                pitch: ByteAngle(turned.1),
                on_ground: true,
            });
            client.write_packet(&EntitySetHeadYawS2c {
                entity_id: VarInt(id),
                head_yaw: yaw,
            });
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Numbers>()
        .add_systems(Startup, lobby.after(super::setup_lobby))
        .add_systems(Update, interact.in_set(GameSet::Input))
        .add_systems(Update, (keepers, counts).in_set(super::LookSet::Build))
        .add_systems(
            Update,
            (add_gaze, look).chain().in_set(super::LookSet::Show),
        );
}

#[cfg(test)]
mod tests;
