//! Team upgrades and traps: what a team owns, the menu that sells them, and the
//! upgrades that act by themselves.

use valence::prelude::*;
use valence::protocol::status_effects::StatusEffect;

use super::effects::ApplyEffect;
use super::matches::Match;
use super::player::{Player, PlayerQuery};
use super::shop::{self, BuyRequest};
use super::signals::{PurchaseRefused, Refusal, UpgradeBought};
use super::{items, GameSet};
use crate::arena;
use crate::config::{Cost, Gameplay, Level, Perk, Prices, Shop, Trap, Upgrade, QUEUE};

/// How often the effects of upgrades are given again.
const PULSE: i64 = 20;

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
    /// Traps in the order in which they go off, by their place in the shop.
    pub traps: [Option<usize>; QUEUE],
}

impl Upgrades {
    fn level(&self, perk: Perk) -> usize {
        usize::from(match perk {
            Perk::Sharpness => self.sharpness.into(),
            Perk::Protection => self.protection,
            Perk::Haste => self.haste,
            Perk::Forge => self.forge,
            Perk::HealPool => self.heal_pool.into(),
            Perk::DragonBuff => self.dragon_buff.into(),
        })
    }

    fn raise(&mut self, perk: Perk) {
        match perk {
            Perk::Sharpness => self.sharpness = true,
            Perk::Protection => self.protection += 1,
            Perk::Haste => self.haste += 1,
            Perk::Forge => self.forge += 1,
            Perk::HealPool => self.heal_pool = true,
            Perk::DragonBuff => self.dragon_buff = true,
        }
    }
}

/// Where the first upgrade, trap and queued trap are shown.
const UPGRADE_SLOTS: usize = 10;
const TRAP_SLOTS: usize = 28;
const QUEUE_SLOTS: usize = 39;

/// Something of the upgrades keeper.
#[derive(Clone, Copy)]
enum Offer<'a> {
    Upgrade(&'a Upgrade),
    Trap(usize, &'a Trap),
}

impl<'a> Offer<'a> {
    fn find(shop: &'a Shop, id: &str) -> Option<Self> {
        let upgrade = shop.upgrades.iter().find(|upgrade| upgrade.id == id);
        upgrade.map(Self::Upgrade).or_else(|| {
            let mut traps = shop.traps.iter().enumerate();
            let trap = traps.find(|(_, trap)| trap.id == id);
            trap.map(|(index, trap)| Self::Trap(index, trap))
        })
    }

    fn name(self) -> &'a str {
        match self {
            Self::Upgrade(upgrade) => &upgrade.name,
            Self::Trap(_, trap) => &trap.name,
        }
    }

    /// The cost of what a team would buy, or `None` if it has all of it.
    fn cost(self, shop: &Shop, owned: &Upgrades) -> Option<Cost> {
        match self {
            Self::Upgrade(upgrade) => {
                let next = upgrade.levels.get(owned.level(upgrade.does));
                next.map(|level| level.cost)
            }
            Self::Trap(..) => {
                let queued = owned.traps.iter().flatten().count();
                shop.trap_costs.get(queued).copied()
            }
        }
    }

    fn apply(self, owned: &mut Upgrades) {
        match self {
            Self::Upgrade(upgrade) => owned.raise(upgrade.does),
            Self::Trap(index, _) => {
                if let Some(free) = owned.traps.iter_mut().find(|slot| slot.is_none()) {
                    *free = Some(index);
                }
            }
        }
    }
}

/// Whether the upgrades keeper has something with this `id`.
pub fn sold(shop: &Shop, id: &str) -> bool {
    Offer::find(shop, id).is_some()
}

/// The slot of the menu that has something with this `id`.
#[allow(dead_code)] // For bots.
pub fn slot_of(shop: &Shop, id: &str) -> Option<u16> {
    (0..54).find(|&slot| chosen(shop, slot) == Some(id))
}

/// What is at a slot of the menu.
pub fn chosen(shop: &Shop, slot: u16) -> Option<&str> {
    let slot = usize::from(slot);
    let trap = slot.checked_sub(TRAP_SLOTS).map(|i| shop.traps.get(i));
    match trap {
        Some(trap) => trap.map(|trap| trap.id.as_str()),
        None => {
            let upgrade = shop.upgrades.get(slot.checked_sub(UPGRADE_SLOTS)?);
            upgrade.map(|upgrade| upgrade.id.as_str())
        }
    }
}

/// The menu as a member of a team sees it.
pub fn menu(
    upgrades: &Upgrades,
    shop: &Shop,
    prices: Prices,
    inventory: &Inventory,
) -> Vec<ItemStack> {
    let mut slots = vec![ItemStack::EMPTY; 45];
    let price = |offer: Offer| {
        let price = offer.cost(shop, upgrades).map(|cost| cost.at(prices));
        price.map(|price| (price, shop::missing(inventory, price)))
    };
    for (slot, upgrade) in (UPGRADE_SLOTS..).zip(&shop.upgrades) {
        let mut more = Vec::new();
        if upgrade.levels.len() > 1 {
            let owned = upgrades.level(upgrade.does);
            let line = |(tier, level): (usize, &Level)| {
                let cost = shop::cost(level.cost.at(prices));
                let color = if tier <= owned { 'a' } else { '7' };
                format!("§{color}Tier {tier}: {}, {cost}", level.text)
            };
            more.extend((1..).zip(&upgrade.levels).map(line));
            more.push(String::new());
        }
        let icon = ItemStack::new(upgrade.icon, 1, None);
        let price = price(Offer::Upgrade(upgrade));
        slots[slot] = shop::offer(icon, &upgrade.name, price, &upgrade.text, &more);
    }
    for (index, trap) in shop.traps.iter().enumerate() {
        let mut shown = ItemStack::new(trap.icon, 1, None);
        let price = price(Offer::Trap(index, trap));
        if price.is_some() {
            shown = shop::offer(shown, &trap.name, price, &trap.text, &[]);
        } else {
            let full = ["§cYour trap queue is full!".to_owned()];
            shop::describe(&mut shown, &trap.name, "red", &full);
        }
        slots[TRAP_SLOTS + index] = shown;
    }
    let queue = upgrades.traps.iter().take(shop.trap_costs.len());
    for (index, trap) in queue.enumerate() {
        let number = index + 1;
        slots[QUEUE_SLOTS + index] = match trap.and_then(|trap| shop.traps.get(trap)) {
            Some(trap) => {
                let name = format!("Trap #{number}: {}", trap.name);
                shop::button(ItemKind::TripwireHook, &name, "green")
            }
            None => {
                let mut glass = ItemStack::new(ItemKind::LightGrayStainedGlass, 1, None);
                let lines = [
                    "§7The next enemy at your base",
                    "§7sets off your first trap.",
                ];
                let name = format!("Trap #{number}: No Trap!");
                shop::describe(&mut glass, &name, "red", &lines.map(str::to_owned));
                glass
            }
        };
    }
    slots
}

fn buy(
    mut matches: Query<&mut Match, Without<Despawned>>,
    mut requests: EventReader<BuyRequest>,
    mut clients: Query<PlayerQuery, Without<Despawned>>,
    mut bought: EventWriter<UpgradeBought>,
    mut refused: EventWriter<PurchaseRefused>,
) {
    for request in requests.read() {
        let player = request.player;
        let Ok(mut entry) = clients.get_mut(player) else {
            continue;
        };
        let mut refuse = |refusal| {
            refused.send(PurchaseRefused { player, refusal });
        };
        let id = entry.player.match_id;
        let Some(mut game) = id.and_then(|id| matches.get_mut(id).ok()) else {
            continue; // Refused by `shop`.
        };
        let shop = game.shop.clone();
        let Some(offer) = Offer::find(&shop, &request.product) else {
            continue; // Sold by `shop`.
        };
        let Some(seat) = shop::at_shop(&entry.player, entry.position.0, &game, true) else {
            refuse(Refusal::TooFar);
            continue;
        };
        let prices = game.mode.prices();
        let owned = &mut game.teams[seat.team].upgrades;
        let Some(price) = offer.cost(&shop, owned).map(|cost| cost.at(prices)) else {
            refuse(Refusal::AlreadyOwned);
            continue;
        };
        let short = shop::missing(&entry.inventory, price);
        if short > 0 {
            refuse(shop::unaffordable(price, short));
            continue;
        }
        offer.apply(owned);
        let currency = items::currency(price.currency);
        items::spend(&mut entry.inventory, currency, price.amount);
        bought.send(UpgradeBought {
            id: seat.id,
            team: seat.team,
            player,
            upgrade: request.product.clone(),
            name: offer.name().to_owned(),
        });
    }
}

/// Gives haste to teams that own it, and healing near a base with a heal pool.
fn pulse(
    server: Res<Server>,
    gameplay: Res<Gameplay>,
    matches: Query<&Match, Without<Despawned>>,
    players: Query<(Entity, &Player, &Position), Without<Despawned>>,
    mut effects: EventWriter<ApplyEffect>,
) {
    if server.current_tick() % PULSE != 0 {
        return;
    }
    let range = gameplay.bases.heal_range;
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
        if upgrades.heal_pool && position.0.distance_squared(base) <= range * range {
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
