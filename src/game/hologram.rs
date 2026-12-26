//! Floating text, as invisible armor stands: over keepers, generators and beds.
//!
//! `spawn` makes a hologram in a world; change its `lines` to change the text,
//! and `remove` it when done. Those in a match go with the match. `personal`
//! is for text that only one client sees.

use valence::entity::armor_stand::{ArmorStandEntityBundle, ArmorStandFlags};
use valence::entity::{entity, HeadYaw};
use valence::equipment::Equipment;
use valence::prelude::*;

use super::format;
use super::generators::Sites;
use super::matches::{Match, MatchId, MatchScoped};
use super::signals::MatchStarted;
use crate::arena;
use crate::config::{Say, Texts};

/// The gap between two lines.
pub const LINE: f64 = 0.28;
/// An armor stand that takes no room and cannot be hit.
const MARKER: i8 = 0x10;

/// Lines of text, the first on top.
#[derive(Component)]
pub struct Hologram {
    pub lines: Vec<String>,
    layer: Entity,
    top: DVec3,
    stands: Vec<Entity>,
}

/// Makes a hologram whose lowest line is at `bottom`. `layer` is the lobby or a
/// match.
pub fn spawn(commands: &mut Commands, layer: Entity, bottom: DVec3, lines: Vec<String>) -> Entity {
    let above = lines.len().saturating_sub(1) as f64 * LINE;
    commands
        .spawn((
            Hologram {
                lines,
                layer,
                top: bottom + DVec3::Y * above,
                stands: Vec::new(),
            },
            MatchScoped(layer),
        ))
        .id()
}

pub fn remove(commands: &mut Commands, hologram: Entity) {
    commands.entity(hologram).insert(Despawned);
}

fn stand(layer: Entity, position: DVec3) -> ArmorStandEntityBundle {
    let mut flags = entity::Flags::default();
    flags.set_invisible(true);
    ArmorStandEntityBundle {
        layer: EntityLayerId(layer),
        position: Position::new(position),
        entity_flags: flags,
        entity_no_gravity: entity::NoGravity(true),
        ..Default::default()
    }
}

/// Gives each line its armor stand, and each stand its text.
fn sync(
    mut commands: Commands,
    mut holograms: Query<&mut Hologram, (Changed<Hologram>, Without<Despawned>)>,
    mut stands: Query<(&mut entity::CustomName, &mut entity::NameVisible)>,
) {
    for mut hologram in &mut holograms {
        let hologram = hologram.bypass_change_detection();
        while hologram.stands.len() > hologram.lines.len() {
            if let Some(extra) = hologram.stands.pop() {
                commands.entity(extra).insert(Despawned);
            }
        }
        for (index, line) in hologram.lines.iter().enumerate() {
            let name = Some(line.clone().into_text());
            let visible = !line.is_empty();
            if let Some(&found) = hologram.stands.get(index) {
                if let Ok((mut custom, mut shown)) = stands.get_mut(found) {
                    if custom.0 != name {
                        custom.0 = name;
                        shown.0 = visible;
                    }
                }
                continue;
            }
            let position = hologram.top - DVec3::Y * (index as f64 * LINE);
            let mut bundle = stand(hologram.layer, position);
            bundle.armor_stand_armor_stand_flags = ArmorStandFlags(MARKER);
            bundle.entity_custom_name = entity::CustomName(name);
            bundle.entity_name_visible = entity::NameVisible(visible);
            hologram.stands.push(commands.spawn(bundle).id());
        }
    }
}

fn take_down(
    mut commands: Commands,
    removed: Query<&Hologram, Added<Despawned>>,
    alive: Query<(), Without<Despawned>>,
) {
    for hologram in &removed {
        for &stand in &hologram.stands {
            if alive.contains(stand) {
                commands.entity(stand).insert(Despawned);
            }
        }
    }
}

fn generator_lines(texts: &Texts, item: ItemKind, tier: u8, left: i64) -> Vec<String> {
    let name = if item == ItemKind::Diamond {
        Say::HoloDiamond
    } else {
        Say::HoloEmerald
    };
    let tier = ["I", "II", "III"][usize::from(tier - 1)];
    vec![
        texts.say(Say::HoloTier, &[("tier", &tier)]),
        texts.say(name, &[]),
        texts.say(Say::HoloSpawns, &[("seconds", &((left + 19) / 20))]),
    ]
}

/// The text over a generator.
#[derive(Component)]
struct GeneratorSign {
    id: MatchId,
    pos: BlockPos,
}

/// The block that turns over a generator.
#[derive(Component)]
struct Spinner;

#[derive(Component)]
struct BedSign {
    id: MatchId,
    team: usize,
}

fn raise(
    mut commands: Commands,
    texts: Res<Texts>,
    mut started: EventReader<MatchStarted>,
    matches: Query<&Match>,
) {
    for event in started.read() {
        let Ok(game) = matches.get(event.id) else {
            continue;
        };
        for site in &game.map.generators {
            let at = arena::feet(site.pos);
            // `update` fills in the time.
            let lines = generator_lines(&texts, site.item, 1, 0);
            let sign = spawn(&mut commands, event.id, at + DVec3::Y * 2.8, lines);
            commands.entity(sign).insert(GeneratorSign {
                id: event.id,
                pos: site.pos,
            });
            let block = if site.item == ItemKind::Diamond {
                ItemKind::DiamondBlock
            } else {
                ItemKind::EmeraldBlock
            };
            let mut worn = Equipment::default();
            worn.set_head(ItemStack::new(block, 1, None));
            // The head of a stand is well above its feet.
            commands.spawn((stand(event.id, at + DVec3::Y * 0.6), worn, Spinner));
        }
        for base in &game.map.bases {
            if !game.teams[base.index].bed {
                continue;
            }
            let at = (arena::feet(base.bed.foot) + arena::feet(base.bed.head)) * 0.5;
            let color = format::color(base.color);
            let lines = vec![texts.say(Say::HoloBed, &[("color", &color), ("team", &base.name())])];
            let sign = spawn(&mut commands, event.id, at + DVec3::Y * 1.2, lines);
            commands.entity(sign).insert(BedSign {
                id: event.id,
                team: base.index,
            });
        }
    }
}

fn update(
    mut commands: Commands,
    server: Res<Server>,
    texts: Res<Texts>,
    matches: Query<(&Match, Option<&Sites>), Without<Despawned>>,
    mut generators: Query<(&GeneratorSign, &mut Hologram), Without<Despawned>>,
    beds: Query<(Entity, &BedSign), Without<Despawned>>,
) {
    let tick = server.current_tick();
    for (sign, mut hologram) in &mut generators {
        let Ok((game, Some(sites))) = matches.get(sign.id) else {
            continue;
        };
        let site = sites.list.iter().find(|site| site.pos == sign.pos);
        let Some(site) = site.filter(|_| game.playing()) else {
            continue;
        };
        let new = generator_lines(&texts, site.item, site.tier, site.next - tick);
        if hologram.lines != new {
            hologram.lines = new;
        }
    }
    for (entity, sign) in &beds {
        if matches
            .get(sign.id)
            .is_ok_and(|(game, _)| game.playing() && !game.teams[sign.team].bed)
        {
            remove(&mut commands, entity);
        }
    }
}

type Spinning = (With<Spinner>, Without<Despawned>);

/// Turns the blocks a little, every other tick.
fn spin(server: Res<Server>, mut spinners: Query<(&mut Look, &mut HeadYaw), Spinning>) {
    let tick = server.current_tick();
    if tick % 2 != 0 {
        return;
    }
    let yaw = (tick.rem_euclid(80) * 9 / 2) as f32;
    for (mut look, mut head) in &mut spinners {
        look.yaw = yaw;
        head.0 = yaw;
    }
}

pub mod personal {
    //! A floating line that one client alone sees.

    use valence::entity::EntityKind;
    use valence::prelude::*;
    use valence::protocol::packets::play::{
        EntitiesDestroyS2c, EntitySpawnS2c, EntityTrackerUpdateS2c,
    };
    use valence::protocol::{ByteAngle, Encode, RawBytes, VarInt, Velocity, WritePacket};

    /// The numbers of these entities count down from here. The game's own count
    /// up from 1.
    pub const FIRST_ID: i32 = -1000;

    fn metadata(text: &str) -> Vec<u8> {
        let mut data = vec![0, 0, 0x20]; // Invisible.
        data.extend([2, 6, 1]);
        // Writing to a vector cannot fail.
        let _ = Text::text(text.to_owned()).encode(&mut data);
        data.extend([3, 8, 1]); // The name shows.
        data.extend([15, 0, super::MARKER as u8]);
        data.push(255);
        data
    }

    pub fn show(client: &mut Client, id: i32, position: DVec3, text: &str) {
        client.write_packet(&EntitySpawnS2c {
            entity_id: VarInt(id),
            object_uuid: Uuid::from_u128(u128::from(id.unsigned_abs()) | 0x5275_7374 << 64),
            kind: VarInt(EntityKind::ARMOR_STAND.get()),
            position,
            pitch: ByteAngle(0),
            yaw: ByteAngle(0),
            head_yaw: ByteAngle(0),
            data: VarInt(0),
            velocity: Velocity([0; 3]),
        });
        rename(client, id, text);
    }

    pub fn rename(client: &mut Client, id: i32, text: &str) {
        let data = metadata(text);
        client.write_packet(&EntityTrackerUpdateS2c {
            entity_id: VarInt(id),
            tracked_values: RawBytes(&data),
        });
    }

    pub fn hide(client: &mut Client, id: i32) {
        client.write_packet(&EntitiesDestroyS2c {
            entity_ids: vec![VarInt(id)].into(),
        });
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (raise, update, spin).chain().in_set(super::LookSet::Build),
    )
    .add_systems(
        Update,
        (sync, take_down).chain().in_set(super::LookSet::Show),
    );
}

#[cfg(test)]
mod tests;
