//! Characters that look like players: the guides in the lobby, the keepers at
//! each base, and those that a host adds. `scenery` puts them up.
//!
//! # Their skins
//!
//! A client shows a skin it is sent only if Mojang signed it, so a character has
//! the skin of a player, as it was signed, or none. Without one a client picks one of the game's own default skins by the ID of
//! the character, so the ID chooses the skin: Steve or Alex until 1.19.2, and
//! one of eighteen since 1.19.3.

use std::collections::HashMap;

use valence::entity::player::{PlayerEntityBundle, PlayerModelParts};
use valence::entity::{EntityId, HeadYaw};
use valence::prelude::*;
use valence::protocol::packets::play::{EntityAnimationS2c, EntitySetHeadYawS2c, RotateS2c};
use valence::protocol::profile::Property;
use valence::protocol::{ByteAngle, VarInt, WritePacket};

use super::commands::{ConsoleCommand, Reply, Sender};
use super::map_menu::{ChooseMap, Purpose};
use super::player::Player;
use super::shop::OpenShop;
use super::GameSet;
use crate::bot::play;
use crate::config::Settings;
use crate::maps::places::{Click, Skin, Spot};

/// How near a player must be for a character to look at them.
const SIGHT: f64 = 6.0;

#[derive(Component, Clone)]
pub struct Npc {
    pub click: Click,
    /// The skin of a player, which Mojang signed.
    pub skin: Vec<Property>,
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

/// How many characters there ever were.
#[derive(Resource, Default)]
pub struct Numbers(u32);

/// Puts a character into a world. `scenery` does it for those of `places.toml`.
pub fn spawn(
    commands: &mut Commands,
    numbers: &mut Numbers,
    layer: Entity,
    spot: Spot,
    skin: &Skin,
    click: Click,
) -> Entity {
    numbers.0 += 1;
    let (default, texture) = match skin {
        Skin::Default(number) => (*number, None),
        Skin::Player { texture, .. } => (0, texture.clone()),
    };
    commands
        .spawn((
            PlayerEntityBundle {
                uuid: UniqueId(skin_uuid(numbers.0, default)),
                layer: EntityLayerId(layer),
                position: Position::new(spot.at),
                look: Look::new(spot.yaw, 0.0),
                head_yaw: HeadYaw(spot.yaw),
                // All the outer layers of the skin.
                player_player_model_parts: PlayerModelParts(127),
                ..Default::default()
            },
            Npc {
                click,
                skin: texture.into_iter().collect(),
                number: numbers.0,
                yaw: spot.yaw,
            },
        ))
        .id()
}

/// What a click can lead to.
#[derive(bevy_ecs::system::SystemParam)]
struct Answers<'w> {
    menus: EventWriter<'w, ChooseMap>,
    shops: EventWriter<'w, OpenShop>,
    commands: EventWriter<'w, ConsoleCommand>,
    replies: EventWriter<'w, Reply>,
}

/// A right click on a character.
#[allow(clippy::type_complexity)] // A system asks for all that it uses.
fn interact(
    settings: Res<Settings>,
    mut events: EventReader<InteractEntityEvent>,
    npcs: Query<(&Npc, &Position, &EntityLayerId, &EntityId), Without<Despawned>>,
    players: Query<(&Position, &EntityLayerId, &Username), (With<Player>, Without<Despawned>)>,
    mut viewers: Query<(&mut Client, &VisibleChunkLayer), Without<Despawned>>,
    mut answers: Answers,
) {
    for event in events.read() {
        if !matches!(event.interact, EntityInteraction::Interact(Hand::Main)) {
            continue;
        }
        let Ok((npc, position, layer, id)) = npcs.get(event.entity) else {
            continue;
        };
        let Ok((from, world, name)) = players.get(event.client) else {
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
        let player = event.client;
        let name = |_: &str| name.0.clone();
        match &npc.click {
            Click::Nothing => {}
            Click::Bots(mode) if !play::possible(&settings, *mode) => {
                let text = "There are no bots here.";
                let to = Sender::Player(player);
                answers.replies.send(Reply::error(to, text));
            }
            Click::Play(mode) | Click::Maps(mode) | Click::Bots(mode) => {
                let purpose = match npc.click {
                    Click::Play(_) => Purpose::Guide,
                    Click::Bots(_) => Purpose::Bots,
                    _ => Purpose::Select,
                };
                let mode = *mode;
                answers.menus.send(ChooseMap {
                    player,
                    mode,
                    purpose,
                    trail: Vec::new(),
                });
            }
            // As if they had typed it, so with their rights and no others.
            Click::Command(line) => {
                answers.commands.send(ConsoleCommand {
                    sender: Sender::Player(player),
                    text: line.fill(name),
                });
            }
            Click::Message(line) => {
                let text = line.fill(name);
                answers.replies.send(Reply::to_player(player, text));
            }
            // Every keeper serves every team.
            Click::Shop | Click::Upgrades => {
                let upgrades = npc.click == Click::Upgrades;
                answers.shops.send(OpenShop { player, upgrades });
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
    mut viewers: Query<(&mut Client, &Position, &VisibleChunkLayer, &mut Gaze), Without<Despawned>>,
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
    app.add_systems(Update, interact.in_set(GameSet::Input))
        .add_systems(
            Update,
            (add_gaze, look).chain().in_set(super::LookSet::Show),
        );
}

#[cfg(test)]
mod tests;
