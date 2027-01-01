//! The floating text of a match: over generators and chests. Nothing may stand over
//! a bed: the text shows through walls.

use valence::entity::HeadYaw;
use valence::equipment::Equipment;
use valence::prelude::*;

use super::generators::Sites;
use super::matches::{Match, MatchId};
use super::signals::MatchStarted;
use super::LookSet;
use crate::arena;
use crate::config::{Say, Texts};
use crate::map::Base;

pub use rustgate_sdk::hologram::*;

/// Chests nearer to each other than this share a text.
const NEXT_TO: f64 = 3.0;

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

/// Where the text over the chests of a base stands: over each, or between them
/// if two texts would run into each other.
fn over_chests(base: &Base) -> Vec<DVec3> {
    let [team, ender] = [base.team_chest, base.ender_chest].map(arena::feet);
    if team.distance(ender) < NEXT_TO {
        vec![(team + ender) * 0.5]
    } else {
        vec![team, ender]
    }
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
        let lines = texts.lines(Say::HoloChest, &[]);
        if lines.iter().all(String::is_empty) {
            continue;
        }
        for at in game.map.bases.iter().flat_map(over_chests) {
            spawn(&mut commands, event.id, at + DVec3::Y * 1.1, lines.clone());
        }
    }
}

fn update(
    server: Res<Server>,
    texts: Res<Texts>,
    matches: Query<(&Match, Option<&Sites>), Without<Despawned>>,
    mut generators: Query<(&GeneratorSign, &mut Hologram), Without<Despawned>>,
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

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, (raise, update, spin).chain().in_set(LookSet::Build));
}

#[cfg(test)]
mod tests;
