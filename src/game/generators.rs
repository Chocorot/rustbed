//! Iron and gold at each forge, diamonds and emeralds at their sites.

use valence::entity::item;
use valence::prelude::*;

use super::drops::{self, Drop};
use super::matches::{Match, Phase};
use super::GameSet;
use crate::arena;
use crate::config::Gameplay;

/// What one site makes, and how often.
struct Source {
    pos: BlockPos,
    item: ItemKind,
    interval: i64,
    limit: i8,
}

fn sources(game: &Match, gameplay: &Gameplay) -> Vec<Source> {
    let rates = &gameplay.generators;
    let mut sources = Vec::new();
    for base in &game.map.bases {
        let team = &game.teams[base.index];
        if team.eliminated {
            continue;
        }
        let speed = if team.upgrades.forge {
            rates.forge_speed
        } else {
            1
        };
        for (item, ticks, limit) in [
            (ItemKind::IronIngot, rates.iron_ticks, rates.iron_limit),
            (ItemKind::GoldIngot, rates.gold_ticks, rates.gold_limit),
        ] {
            sources.extend(base.forges().map(|pos| Source {
                pos,
                item,
                interval: ticks / speed,
                limit,
            }));
        }
    }
    sources.extend(game.map.generators.iter().map(|site| {
        let (interval, limit) = if site.item == ItemKind::Diamond {
            (rates.diamond_ticks, rates.diamond_limit)
        } else {
            (rates.emerald_ticks, rates.emerald_limit)
        };
        Source {
            pos: site.pos,
            item: site.item,
            interval,
            limit,
        }
    }));
    sources
}

/// Adds to the pile at each site that is due.
fn run(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<(Entity, &Match), Without<Despawned>>,
    drops: Query<(Entity, &Drop, &Position, &item::Stack), Without<Despawned>>,
) {
    for (id, game) in &matches {
        let Phase::Playing { started } = game.phase else {
            continue;
        };
        let elapsed = server.current_tick() - started;
        if elapsed <= 0 {
            continue;
        }
        for source in sources(game, &gameplay) {
            if elapsed % source.interval.max(1) != 0 {
                continue;
            }
            // Gold lies beside the iron.
            let beside = if source.item == ItemKind::GoldIngot {
                0.25
            } else {
                0.0
            };
            let position = arena::feet(source.pos) + DVec3::new(beside, 0.2, 0.0);
            let pile = drops.iter().find(|(_, drop, point, stack)| {
                drop.id == id
                    && drop.thrown_until.is_none()
                    && point.0 == position
                    && stack.0.item == source.item
            });
            if let Some((entity, _, _, stack)) = pile {
                if stack.0.count < source.limit {
                    let next = stack.0.count + 1;
                    commands.entity(entity).insert(item::Stack(ItemStack::new(
                        source.item,
                        next,
                        None,
                    )));
                }
            } else {
                let stack = ItemStack::new(source.item, 1, None);
                drops::spawn(&mut commands, id, position, stack, None);
            }
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        // New items can be picked up in the same tick.
        run.in_set(GameSet::Simulate).before(drops::DropSystems),
    );
}
