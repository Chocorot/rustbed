//! Iron and gold at each forge, diamonds and emeralds at their sites. The
//! timeline raises the tiers of the diamond and emerald sites.

use valence::entity::item;
use valence::prelude::*;

use super::drops::{self, Drop};
use super::matches::{Match, Phase};
use super::signals::TimelineReached;
use super::GameSet;
use crate::arena;
use crate::config::{Gameplay, TimelineStep};

/// How far a generated item may have moved and still belong to its pile.
const PILE: f64 = 0.75;

/// One thing that one place makes, for those who show it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Site {
    pub pos: BlockPos,
    /// The team of a forge.
    pub team: Option<usize>,
    pub item: ItemKind,
    /// 1 to 3 for diamonds and emeralds, the forge's tier for a base.
    pub tier: u8,
    /// The tick of the next item.
    pub next: i64,
}

/// The generators of a match.
#[derive(Component, Debug)]
pub struct Sites {
    pub list: Vec<Site>,
    pub diamond_tier: u8,
    pub emerald_tier: u8,
}

impl Default for Sites {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            diamond_tier: 1,
            emerald_tier: 1,
        }
    }
}

/// How often a site makes an item, and how many may lie there.
struct Rate {
    interval: i64,
    limit: i8,
    tier: u8,
}

/// What a base makes of iron, gold or emeralds. `None` if it does not.
fn forge_rate(gameplay: &Gameplay, item: ItemKind, forge: u8, team_size: usize) -> Option<Rate> {
    let rates = &gameplay.generators;
    let teams = team_size >= 3;
    // Percent of the plain speed: Iron, Golden, Emerald and Molten Forge.
    let speed = rates.forge_speed.max(1) * 100;
    let percent = match forge {
        0 => 100,
        1 => (100 + speed) / 2,
        2 | 3 => speed,
        _ => speed + 100,
    };
    let (ticks, limit) = match item {
        ItemKind::IronIngot if teams => (rates.team_iron_ticks, rates.iron_limit),
        ItemKind::IronIngot => (rates.iron_ticks, rates.iron_limit),
        ItemKind::GoldIngot if teams => (rates.team_gold_ticks, rates.gold_limit),
        ItemKind::GoldIngot => (rates.gold_ticks, rates.gold_limit),
        _ if forge >= 3 => {
            return Some(Rate {
                interval: rates.forge_emerald_ticks,
                limit: rates.emerald_limit,
                tier: forge,
            })
        }
        _ => return None,
    };
    Some(Rate {
        interval: (ticks * 100 / percent).max(1),
        limit,
        tier: forge,
    })
}

/// A diamond or emerald site.
fn site_rate(gameplay: &Gameplay, item: ItemKind, sites: &Sites, team_size: usize) -> Rate {
    let rates = &gameplay.generators;
    let (tier, ticks, limit) = if item == ItemKind::Diamond {
        let ticks = [
            rates.diamond_ticks,
            rates.diamond_two_ticks,
            rates.diamond_three_ticks,
        ];
        (sites.diamond_tier, ticks, rates.diamond_limit)
    } else if team_size >= 3 {
        let ticks = [
            rates.team_emerald_ticks,
            rates.team_emerald_two_ticks,
            rates.team_emerald_three_ticks,
        ];
        (sites.emerald_tier, ticks, rates.emerald_limit)
    } else {
        let ticks = [
            rates.emerald_ticks,
            rates.emerald_two_ticks,
            rates.emerald_three_ticks,
        ];
        (sites.emerald_tier, ticks, rates.emerald_limit)
    };
    Rate {
        interval: ticks[usize::from(tier.clamp(1, 3)) - 1].max(1),
        limit,
        tier,
    }
}

/// Every site of a match with its rate now.
fn wanted(game: &Match, sites: &Sites, gameplay: &Gameplay) -> Vec<(Site, Rate)> {
    let size = game.mode.team_size();
    let mut wanted = Vec::new();
    let mut add = |pos, team, item, rate: Rate| {
        let site = Site {
            pos,
            team,
            item,
            tier: rate.tier,
            next: 0,
        };
        wanted.push((site, rate));
    };
    for base in &game.map.bases {
        let team = &game.teams[base.index];
        if team.eliminated {
            continue;
        }
        for item in [ItemKind::IronIngot, ItemKind::GoldIngot, ItemKind::Emerald] {
            for pos in base.forges() {
                if let Some(rate) = forge_rate(gameplay, item, team.upgrades.forge, size) {
                    add(pos, Some(base.index), item, rate);
                }
            }
        }
    }
    for site in &game.map.generators {
        let rate = site_rate(gameplay, site.item, sites, size);
        add(site.pos, None, site.item, rate);
    }
    wanted
}

/// Where the items of a site appear. Gold and emeralds lie beside the iron.
fn spot(site: &Site) -> DVec3 {
    let beside = match (site.team, site.item) {
        (Some(_), ItemKind::GoldIngot) => 0.25,
        (Some(_), ItemKind::Emerald) => -0.25,
        _ => 0.0,
    };
    arena::feet(site.pos) + DVec3::new(beside, 0.2, 0.0)
}

fn raise_tiers(
    mut reached: EventReader<TimelineReached>,
    mut matches: Query<&mut Sites, Without<Despawned>>,
) {
    for event in reached.read() {
        let Ok(mut sites) = matches.get_mut(event.id) else {
            continue;
        };
        match event.step {
            TimelineStep::DiamondTwo => sites.diamond_tier = sites.diamond_tier.max(2),
            TimelineStep::DiamondThree => sites.diamond_tier = 3,
            TimelineStep::EmeraldTwo => sites.emerald_tier = sites.emerald_tier.max(2),
            TimelineStep::EmeraldThree => sites.emerald_tier = 3,
            _ => {}
        }
    }
}

/// Adds to the pile at each site that is due.
fn run(
    mut commands: Commands,
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    mut matches: Query<(Entity, &Match, Option<&mut Sites>), Without<Despawned>>,
    drops: Query<(Entity, &Drop, &Position, &item::Stack), Without<Despawned>>,
) {
    let tick = server.current_tick();
    for (id, game, sites) in &mut matches {
        let Some(mut sites) = sites else {
            commands.entity(id).insert(Sites::default());
            continue;
        };
        let Phase::Playing { started } = game.phase else {
            continue;
        };
        let mut list = Vec::new();
        for (mut site, rate) in wanted(game, &sites, &gameplay) {
            let known = sites.list.iter().find(|known| {
                known.pos == site.pos && known.team == site.team && known.item == site.item
            });
            // A new site counts from the start, or from when it appears. A
            // faster one does not wait out its old interval.
            let since = if sites.list.is_empty() { started } else { tick };
            site.next = known.map_or(since + rate.interval, |known| known.next);
            site.next = site.next.min(tick + rate.interval);
            if tick >= site.next {
                site.next = tick + rate.interval;
                produce(&mut commands, id, &site, rate.limit, &drops);
            }
            list.push(site);
        }
        sites.list = list;
    }
}

fn produce(
    commands: &mut Commands,
    id: Entity,
    site: &Site,
    limit: i8,
    drops: &Query<(Entity, &Drop, &Position, &item::Stack), Without<Despawned>>,
) {
    let position = spot(site);
    let mut piles = drops.iter().filter(|(_, drop, point, stack)| {
        drop.id == id
            && drop.thrown_until.is_none()
            && point.0.distance_squared(position) <= PILE * PILE
            && stack.0.item == site.item
    });
    let Some((entity, _, _, stack)) = piles.next() else {
        let stack = ItemStack::new(site.item, 1, None);
        drops::spawn(commands, id, position, stack, None);
        return;
    };
    let lying: i32 = piles.map(|(.., stack)| i32::from(stack.0.count)).sum();
    if lying + i32::from(stack.0.count) < i32::from(limit) {
        let next = stack.0.count + 1;
        let stack = ItemStack::new(site.item, next, None);
        commands.entity(entity).insert(item::Stack(stack));
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        // New items can be picked up in the same tick.
        (raise_tiers, run)
            .chain()
            .in_set(GameSet::Simulate)
            .before(drops::DropSystems),
    );
}

#[cfg(test)]
mod tests;
