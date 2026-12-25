//! Team upgrades and traps: what a team owns, the menu that sells them, and the
//! upgrades that act by themselves.

use valence::prelude::*;
use valence::protocol::status_effects::StatusEffect;

use super::effects::ApplyEffect;
use super::matches::Match;
use super::player::{Player, PlayerQuery};
use super::shop::{self, BuyRequest};
use super::signals::{PurchaseRefused, Refusal, UpgradeBought};
use super::traps::Trap;
use super::{items, GameSet};
use crate::arena;
use crate::config::{Gameplay, Price};

/// How often the effects of upgrades are given again.
const PULSE: i64 = 20;
/// How near the bed the heal pool works, in blocks.
const HEAL_RANGE: f64 = 12.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Upgrades {
    /// 0 without, then Iron, Golden, Emerald and Molten Forge.
    pub forge: u8,
    /// Stronger sword hits.
    pub sharpness: bool,
    /// Levels, 0 without the upgrade.
    pub protection: u8,
    pub haste: u8,
    pub heal_pool: bool,
    /// Sudden death sends two dragons for this team.
    pub dragon_buff: bool,
    /// Traps in the order in which they go off.
    pub traps: [Option<Trap>; 3],
}

pub enum Offer {
    Upgrade {
        max: u8,
        level: fn(&Upgrades) -> u8,
        raise: fn(&mut Upgrades),
    },
    Trap(Trap),
}

pub struct Upgrade {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: ItemKind,
    /// Its place in the menu.
    slot: u16,
    text: &'static str,
    offer: Offer,
}

const fn upgrade(
    id: &'static str,
    name: &'static str,
    icon: ItemKind,
    slot: u16,
    text: &'static str,
    offer: Offer,
) -> Upgrade {
    Upgrade {
        id,
        name,
        icon,
        slot,
        text,
        offer,
    }
}

const fn levels(max: u8, level: fn(&Upgrades) -> u8, raise: fn(&mut Upgrades)) -> Offer {
    Offer::Upgrade { max, level, raise }
}

pub const UPGRADES: [Upgrade; 10] = [
    upgrade(
        "sharpness",
        "Sharpened Swords",
        ItemKind::IronSword,
        10,
        "Sharpness for your team's swords and axes.",
        levels(1, |u| u.sharpness.into(), |u| u.sharpness = true),
    ),
    upgrade(
        "protection",
        "Reinforced Armor",
        ItemKind::IronChestplate,
        11,
        "Protection I to IV for your team's armor.",
        levels(4, |u| u.protection, |u| u.protection += 1),
    ),
    upgrade(
        "haste",
        "Maniac Miner",
        ItemKind::GoldenPickaxe,
        12,
        "Haste I and II for your team.",
        levels(2, |u| u.haste, |u| u.haste += 1),
    ),
    upgrade(
        "forge",
        "Forge",
        ItemKind::Furnace,
        13,
        "Iron, Golden, Emerald and Molten: more resources at your base.",
        levels(4, |u| u.forge, |u| u.forge += 1),
    ),
    upgrade(
        "heal_pool",
        "Heal Pool",
        ItemKind::Beacon,
        14,
        "Your team heals near its base.",
        levels(1, |u| u.heal_pool.into(), |u| u.heal_pool = true),
    ),
    upgrade(
        "dragon_buff",
        "Dragon Buff",
        ItemKind::DragonEgg,
        15,
        "Two dragons for your team in sudden death.",
        levels(1, |u| u.dragon_buff.into(), |u| u.dragon_buff = true),
    ),
    upgrade(
        "its_a_trap",
        "It's a Trap!",
        ItemKind::TripwireHook,
        28,
        "Blinds and slows the next enemy for 8 seconds.",
        Offer::Trap(Trap::Trespass),
    ),
    upgrade(
        "counter_offensive",
        "Counter-Offensive Trap",
        ItemKind::Feather,
        29,
        "Speed and jumping for your team for 15 seconds.",
        Offer::Trap(Trap::CounterOffensive),
    ),
    upgrade(
        "alarm_trap",
        "Alarm Trap",
        ItemKind::RedstoneTorch,
        30,
        "Shows an invisible enemy and warns your team.",
        Offer::Trap(Trap::Alarm),
    ),
    upgrade(
        "miner_fatigue",
        "Miner Fatigue Trap",
        ItemKind::IronPickaxe,
        31,
        "Slows the next enemy's mining for 10 seconds.",
        Offer::Trap(Trap::MinerFatigue),
    ),
];

/// Where the queued traps are shown.
const QUEUE_SLOTS: [u16; 3] = [39, 40, 41];

/// The price name of what a team would buy, or `None` if it has all of it.
fn price_name(upgrade: &Upgrade, upgrades: &Upgrades) -> Option<String> {
    match upgrade.offer {
        Offer::Upgrade { max, level, .. } => {
            let level = level(upgrades);
            let numbered = || format!("{}_{}", upgrade.id, level + 1);
            (level < max).then(|| {
                if max == 1 {
                    upgrade.id.to_owned()
                } else {
                    numbered()
                }
            })
        }
        Offer::Trap(_) => {
            let queued = upgrades.traps.iter().flatten().count();
            (queued < upgrades.traps.len()).then(|| format!("trap_{}", queued + 1))
        }
    }
}

fn apply(upgrade: &Upgrade, upgrades: &mut Upgrades) {
    match upgrade.offer {
        Offer::Upgrade { raise, .. } => raise(upgrades),
        Offer::Trap(trap) => {
            if let Some(free) = upgrades.traps.iter_mut().find(|slot| slot.is_none()) {
                *free = Some(trap);
            }
        }
    }
}

/// The upgrade at a slot of the menu.
pub fn chosen(slot: u16) -> Option<&'static str> {
    let upgrade = UPGRADES.iter().find(|upgrade| upgrade.slot == slot);
    upgrade.map(|upgrade| upgrade.id)
}

/// The menu as a member of a team sees it.
pub fn menu(
    upgrades: &Upgrades,
    gameplay: &Gameplay,
    team_size: usize,
    inventory: &Inventory,
) -> Vec<ItemStack> {
    let mut slots = vec![ItemStack::EMPTY; 45];
    for upgrade in &UPGRADES {
        let price: Option<Price> =
            price_name(upgrade, upgrades).and_then(|name| gameplay.cost(&name, team_size));
        let price = price.map(|price| (price, shop::missing(inventory, price)));
        let owned = match upgrade.offer {
            Offer::Upgrade { max, level, .. } => {
                format!("Owned: {} of {max}.", level(upgrades))
            }
            Offer::Trap(_) if price.is_none() => "The trap queue is full.".to_owned(),
            Offer::Trap(_) => "Joins your trap queue.".to_owned(),
        };
        let icon = ItemStack::new(upgrade.icon, 1, None);
        let lines = [upgrade.text, &owned];
        slots[usize::from(upgrade.slot)] = shop::offer(icon, upgrade.name, price, &lines);
    }
    for (number, (trap, slot)) in (1..).zip(upgrades.traps.iter().zip(QUEUE_SLOTS)) {
        slots[usize::from(slot)] = match trap {
            Some(trap) => {
                let name = format!("Trap {number}: {}", trap.name());
                shop::button(ItemKind::TripwireHook, &name, "green")
            }
            None => {
                let name = format!("Trap {number}: none");
                shop::button(ItemKind::LightGrayStainedGlass, &name, "gray")
            }
        };
    }
    slots
}

fn buy(
    gameplay: Res<Gameplay>,
    mut matches: Query<&mut Match, Without<Despawned>>,
    mut requests: EventReader<BuyRequest>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut bought: EventWriter<UpgradeBought>,
    mut refused: EventWriter<PurchaseRefused>,
) {
    for request in requests.read() {
        let Some(upgrade) = UPGRADES.iter().find(|u| u.id == request.product) else {
            continue; // Sold by `shop`.
        };
        let player = request.player;
        let Ok(mut entry) = clients.get_mut(player) else {
            continue;
        };
        let mut refuse = |refusal| {
            refused.send(PurchaseRefused { player, refusal });
        };
        let id = entry.player.match_id;
        let game = id.and_then(|id| matches.get_mut(id).ok());
        let seat = game.and_then(|game| {
            shop::at_shop(&entry.player, entry.position.0, &game, true).map(|seat| (game, seat))
        });
        let Some((mut game, seat)) = seat else {
            refuse(Refusal::TooFar);
            continue;
        };
        let team_size = game.mode.team_size();
        let owned = &mut game.teams[seat.team].upgrades;
        let price = price_name(upgrade, owned).and_then(|name| gameplay.cost(&name, team_size));
        let Some(price) = price else {
            refuse(Refusal::AlreadyOwned);
            continue;
        };
        if shop::missing(&entry.inventory, price) > 0 {
            refuse(Refusal::CannotAfford(shop::cost(price)));
            continue;
        }
        apply(upgrade, owned);
        let currency = items::currency(price.currency);
        items::spend(&mut entry.inventory, currency, price.amount);
        bought.send(UpgradeBought {
            id: seat.id,
            team: seat.team,
            player,
            upgrade: upgrade.id,
            name: upgrade.name,
        });
    }
}

/// Gives haste to teams that own it, and healing near a base with a heal pool.
fn pulse(
    server: Res<Server>,
    matches: Query<&Match, Without<Despawned>>,
    players: Query<(Entity, &Player, &Position), Without<Despawned>>,
    mut effects: EventWriter<ApplyEffect>,
) {
    if server.current_tick() % PULSE != 0 {
        return;
    }
    for (entity, player, position) in &players {
        let Some(seat) = player.alive() else {
            continue;
        };
        let Some(game) = matches.get(seat.id).ok().filter(|game| game.playing()) else {
            continue;
        };
        let upgrades = &game.teams[seat.team].upgrades;
        let mut give = |effect, level| {
            effects.send(ApplyEffect {
                player: entity,
                effect,
                level,
                // Long enough to last until the next pulse without flickering.
                ticks: PULSE * 3,
            });
        };
        if upgrades.haste > 0 {
            give(StatusEffect::Haste, upgrades.haste);
        }
        let base = arena::center(game.base(seat.team).bed.foot);
        if upgrades.heal_pool && position.0.distance_squared(base) <= HEAL_RANGE * HEAL_RANGE {
            give(StatusEffect::Regeneration, 1);
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, buy.in_set(GameSet::Act).after(shop::ChoiceSystems))
        .add_systems(Update, pulse.in_set(GameSet::Simulate));
}

#[cfg(test)]
mod tests;
