//! What the game knows as plain data for the feed, and back again for programs in Rust
//! that use the types of Rustbed.

use rustbed_feed::{self as feed, Cell};
use valence::nbt::{from_binary, to_binary};
use valence::prelude::*;

use crate::arena::TeamColor;
use crate::game::items::{Armor, Gear};
use crate::game::upgrades::Upgrades;
use crate::map::{Base, Bed, Blocks, GeneratorSite, Map, Region, Zone};

pub fn cell(pos: BlockPos) -> Cell {
    [pos.x, pos.y, pos.z]
}

pub fn pos([x, y, z]: Cell) -> BlockPos {
    BlockPos::new(x, y, z)
}

fn corners(region: Region) -> feed::Box3 {
    let (min, max) = (cell(region.min), cell(region.max));
    feed::Box3 { min, max }
}

fn region(corners: feed::Box3) -> Region {
    let (min, max) = (pos(corners.min), pos(corners.max));
    Region { min, max }
}

/// A map for the feed.
pub fn map(map: &Map, id: u32) -> feed::Map {
    let bases = map.bases.iter().map(|base| feed::Base {
        color: base.name().to_ascii_lowercase(),
        spawn: base.spawn,
        yaw: base.yaw,
        bed: base.bed_blocks().map(cell),
        shop: cell(base.shop),
        upgrades: cell(base.upgrades),
        forges: base.forges().map(cell).collect(),
        team_chest: cell(base.team_chest),
        ender_chest: cell(base.ender_chest),
    });
    let generators = map.generators.iter().map(|site| feed::Generator {
        at: cell(site.pos),
        item: site.item.to_raw(),
    });
    let zones = map.zones.iter().map(|zone| feed::Zone {
        at: cell(zone.at),
        radius: zone.radius,
    });
    let sections = map.blocks.sections().map(|(at, blocks)| {
        let blocks = blocks.iter().map(|state| state.to_raw());
        feed::Section::pack(at, blocks)
    });
    feed::Map {
        id,
        name: map.name.clone(),
        title: map.title.clone(),
        bases: bases.collect(),
        generators: generators.collect(),
        waiting: corners(map.waiting_area),
        build: corners(map.build),
        void_height: map.void_height,
        zones: zones.collect(),
        bed_free: map.bed_free,
        sections: sections.collect(),
    }
}

/// The map of a feed. What the feed leaves out is empty. `None` if it makes no sense.
pub fn read_map(from: &feed::Map) -> Option<Map> {
    let base = |(index, base): (usize, &feed::Base)| {
        let color = TeamColor::ALL
            .into_iter()
            .find(|color| color.name().eq_ignore_ascii_case(&base.color))?;
        let (forge, more) = base.forges.split_first()?;
        let [foot, head] = base.bed.map(pos);
        let facing = match (head.x - foot.x, head.z - foot.z) {
            (1, _) => PropValue::East,
            (-1, _) => PropValue::West,
            (_, 1) => PropValue::South,
            _ => PropValue::North,
        };
        Some(Base {
            index,
            color,
            spawn: base.spawn,
            yaw: base.yaw,
            bed: Bed { foot, head, facing },
            shop: pos(base.shop),
            upgrades: pos(base.upgrades),
            forge: pos(*forge),
            extra_forges: more.iter().copied().map(pos).collect(),
            shop_yaw: 0.0,
            upgrades_yaw: 0.0,
            team_chest: pos(base.team_chest),
            ender_chest: pos(base.ender_chest),
        })
    };
    let generator = |site: &feed::Generator| {
        Some(GeneratorSite {
            pos: pos(site.at),
            item: ItemKind::from_raw(site.item)?,
        })
    };
    let mut blocks = Blocks::default();
    for section in &from.sections {
        let states: Option<Vec<_>> = section.blocks().map(BlockState::from_raw).collect();
        blocks.insert(section.at, states?.try_into().ok()?);
    }
    let zones = from.zones.iter().map(|zone| Zone {
        at: pos(zone.at),
        radius: zone.radius,
    });
    Some(Map {
        name: from.name.clone(),
        title: from.title.clone(),
        author: String::new(),
        modes: Vec::new(),
        bases: from
            .bases
            .iter()
            .enumerate()
            .map(base)
            .collect::<Option<_>>()?,
        generators: from
            .generators
            .iter()
            .map(generator)
            .collect::<Option<_>>()?,
        waiting_spawn: [0.0; 3],
        waiting_area: region(from.waiting),
        spectator_spawn: [0.0; 3],
        build: region(from.build),
        void_height: from.void_height,
        zones: zones.collect(),
        bed_free: from.bed_free,
        rates: Default::default(),
        places: Default::default(),
        blocks,
        block_entities: Default::default(),
        chunks: Default::default(),
    })
}

/// Everything in an inventory that is not empty.
pub fn bag(inventory: &Inventory) -> Vec<feed::Stack> {
    let filled = inventory.slots().enumerate();
    let filled = filled.filter(|(_, stack)| !stack.is_empty());
    filled
        .map(|(slot, stack)| {
            let mut nbt = Vec::new();
            if let Some(data) = &stack.nbt {
                if to_binary(data, &mut nbt, "").is_err() {
                    nbt.clear();
                }
            }
            feed::Stack {
                slot: slot as u16,
                item: stack.item.to_raw(),
                count: stack.count,
                nbt,
            }
        })
        .collect()
}

/// Fills an inventory with what a feed says, and with nothing else.
pub fn unpack(bag: &[feed::Stack], inventory: &mut Inventory) {
    let slots = inventory.slot_count();
    for slot in 0..slots {
        inventory.set_slot(slot, ItemStack::EMPTY);
    }
    for stack in bag.iter().filter(|stack| stack.slot < slots) {
        let Some(item) = ItemKind::from_raw(stack.item) else {
            continue;
        };
        let nbt = from_binary(&mut &stack.nbt[..]).ok().map(|(nbt, _)| nbt);
        let nbt = nbt.filter(|_| !stack.nbt.is_empty());
        inventory.set_slot(stack.slot, ItemStack::new(item, stack.count, nbt));
    }
}

impl From<Gear> for feed::Gear {
    fn from(gear: Gear) -> Self {
        Self {
            armor: gear.armor as u8,
            pickaxe: gear.pickaxe,
            axe: gear.axe,
            shears: gear.shears,
        }
    }
}

impl From<feed::Gear> for Gear {
    fn from(from: feed::Gear) -> Self {
        let mut gear = Self::default();
        gear.armor = match from.armor {
            0 => Armor::Leather,
            1 => Armor::Chain,
            2 => Armor::Iron,
            _ => Armor::Diamond,
        };
        (gear.pickaxe, gear.axe, gear.shears) = (from.pickaxe, from.axe, from.shears);
        gear
    }
}

impl From<Upgrades> for feed::Upgrades {
    fn from(from: Upgrades) -> Self {
        Self {
            forge: from.forge,
            sharpness: from.sharpness,
            protection: from.protection,
            haste: from.haste,
            heal_pool: from.heal_pool,
            dragon_buff: from.dragon_buff,
            traps: from.traps,
        }
    }
}

impl From<feed::Upgrades> for Upgrades {
    fn from(from: feed::Upgrades) -> Self {
        Self {
            forge: from.forge,
            sharpness: from.sharpness,
            protection: from.protection,
            haste: from.haste,
            heal_pool: from.heal_pool,
            dragon_buff: from.dragon_buff,
            traps: from.traps,
        }
    }
}

#[cfg(test)]
mod tests;
