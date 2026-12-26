//! How fast a block breaks, by the rules of the vanilla client, which works it
//! out for itself. The server only has to refuse what is clearly too fast.

use valence::prelude::*;

/// What a player digs with and where they stand.
#[derive(Clone, Copy, Debug)]
pub struct Digger {
    pub item: ItemKind,
    pub efficiency: u8,
    pub haste: u8,
    pub fatigue: u8,
    pub head_in_water: bool,
    pub on_ground: bool,
}

impl Digger {
    /// Someone who stands on the ground, without upgrades.
    pub fn with(item: ItemKind) -> Self {
        Self {
            item,
            efficiency: 0,
            haste: 0,
            fatigue: 0,
            head_in_water: false,
            on_ground: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Pickaxe,
    Axe,
    Shovel,
    Shears,
    Sword,
    Other,
}

/// The kind of a tool and its speed where it fits.
fn tool(item: ItemKind) -> (Tool, f64) {
    let name = item.to_str();
    let speed = match name.split('_').next() {
        Some("wooden") => 2.0,
        Some("stone") => 4.0,
        Some("iron") => 6.0,
        Some("diamond") => 8.0,
        Some("golden") => 12.0,
        _ => 1.0,
    };
    let kind = if item == ItemKind::Shears {
        Tool::Shears
    } else if name.ends_with("_pickaxe") {
        Tool::Pickaxe
    } else if name.ends_with("_axe") {
        Tool::Axe
    } else if name.ends_with("_shovel") {
        Tool::Shovel
    } else if name.ends_with("_sword") {
        Tool::Sword
    } else {
        Tool::Other
    };
    (kind, speed)
}

/// What a block takes: its hardness, the tool that is faster on it, and
/// whether only that tool gets the full speed of breaking.
fn block(state: BlockState) -> (f64, Tool, bool) {
    let name = state.to_kind().to_str();
    let has = |part: &str| name.ends_with(part);
    if has("_wool") {
        (0.8, Tool::Shears, false)
    } else if has("_bed") {
        (0.2, Tool::Other, false)
    } else if has("glass") || has("glass_pane") {
        (0.3, Tool::Other, false)
    } else if has("_leaves") {
        (0.2, Tool::Shears, false)
    } else if has("_planks") || has("_log") || has("_wood") || has("_fence") {
        (2.0, Tool::Axe, false)
    } else if name == "ladder" {
        (0.4, Tool::Axe, false)
    } else if name == "bookshelf" {
        (1.5, Tool::Axe, false)
    } else if name == "netherrack" {
        (0.4, Tool::Pickaxe, true)
    } else if name == "quartz_block" {
        (0.8, Tool::Pickaxe, true)
    } else if name == "glowstone" || name == "sea_lantern" {
        (0.3, Tool::Other, false)
    } else if name == "clay" {
        (0.6, Tool::Shovel, false)
    } else if name == "gold_block" || name == "lapis_block" {
        (3.0, Tool::Pickaxe, true)
    } else if ["coal", "iron", "diamond", "emerald", "redstone"]
        .iter()
        .any(|of| name.strip_suffix("_block") == Some(of))
    {
        (5.0, Tool::Pickaxe, true)
    } else if ["bricks", "nether_bricks", "mossy_cobblestone"].contains(&name) {
        (2.0, Tool::Pickaxe, true)
    } else if ["granite", "diorite", "andesite", "prismarine"]
        .iter()
        .any(|of| name.ends_with(of))
    {
        (1.5, Tool::Pickaxe, true)
    } else if has("terracotta") {
        (1.25, Tool::Pickaxe, true)
    } else if name == "end_stone" {
        (3.0, Tool::Pickaxe, true)
    } else if name == "obsidian" {
        (50.0, Tool::Pickaxe, true)
    } else if name == "cobweb" {
        (4.0, Tool::Sword, true)
    } else if name == "sponge" || name == "wet_sponge" {
        (0.6, Tool::Other, false)
    } else if name == "tnt" || name == "torch" || name == "fire" {
        (0.0, Tool::Other, false)
    } else if has("sandstone") {
        (0.8, Tool::Pickaxe, true)
    } else if name == "cobblestone" {
        (2.0, Tool::Pickaxe, true)
    } else if name == "stone" || has("_bricks") {
        (1.5, Tool::Pickaxe, true)
    } else if name == "dirt" || name == "coarse_dirt" || name == "sand" {
        (0.5, Tool::Shovel, false)
    } else if name == "grass_block" || name == "gravel" {
        (0.6, Tool::Shovel, false)
    } else {
        (1.0, Tool::Other, false)
    }
}

/// The tool that is faster on a block, if it is one of the three that clients
/// since 1.17 have to be told about.
pub fn fitting(kind: BlockKind) -> Option<&'static str> {
    match block(kind.to_state()).1 {
        Tool::Pickaxe => Some("pickaxe"),
        Tool::Axe => Some("axe"),
        Tool::Shovel => Some("shovel"),
        _ => None,
    }
}

/// The part of the block that one tick of digging breaks off.
pub fn progress(state: BlockState, digger: Digger, haste_per_level: f64) -> f64 {
    let (hardness, fits, needed) = block(state);
    if hardness <= 0.0 {
        return 1.0;
    }
    let (kind, tier_speed) = tool(digger.item);
    let web = state.to_kind() == BlockKind::Cobweb;
    let right = kind == fits || (web && kind == Tool::Shears);
    let mut speed = match kind {
        _ if !right => 1.0,
        Tool::Shears if fits == Tool::Shears && state.to_kind().to_str().ends_with("_wool") => 5.0,
        Tool::Shears | Tool::Sword => 15.0,
        _ => tier_speed,
    };
    let diamond = digger.item == ItemKind::DiamondPickaxe;
    let harvests = !needed || (right && (state.to_kind() != BlockKind::Obsidian || diamond));
    if speed > 1.0 && digger.efficiency > 0 {
        speed += f64::from(digger.efficiency).powi(2) + 1.0;
    }
    speed *= 1.0 + haste_per_level * f64::from(digger.haste);
    speed *= 0.3_f64.powi(digger.fatigue.min(4).into());
    if digger.head_in_water {
        speed /= 5.0;
    }
    if !digger.on_ground {
        speed /= 5.0;
    }
    speed / hardness / if harvests { 30.0 } else { 100.0 }
}

/// The fewest ticks between start and end of a dig that the server takes, when
/// each tick breaks off `progress` and `leniency` of the vanilla time must have
/// passed. 0 breaks at once, and clients then report only the start.
pub fn ticks(progress: f64, leniency: f64) -> i64 {
    if progress >= 1.0 {
        0
    } else {
        // Also what the vanilla server allows: it counts the starting tick.
        ((leniency / progress).ceil() as i64 - 1).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ticks that a vanilla client takes.
    fn full(state: BlockState, digger: Digger) -> i64 {
        (1.0 / progress(state, digger, 0.2) - 1e-9).ceil() as i64
    }

    #[test]
    fn breaking_times_are_vanilla() {
        let hand = Digger::with(ItemKind::Air);
        let shears = Digger::with(ItemKind::Shears);
        let diamond = Digger::with(ItemKind::DiamondPickaxe);
        assert_eq!(full(BlockState::WHITE_WOOL, hand), 24);
        assert_eq!(full(BlockState::WHITE_WOOL, shears), 5);
        assert_eq!(full(BlockState::TERRACOTTA, hand), 125);
        assert_eq!(full(BlockState::TERRACOTTA, diamond), 5);
        assert_eq!(full(BlockState::OAK_PLANKS, hand), 60);
        assert_eq!(full(BlockState::END_STONE, diamond), 12);
        assert_eq!(full(BlockState::OBSIDIAN, diamond), 188);
        assert_eq!(full(BlockState::OBSIDIAN, hand), 5_000);
        let better = Digger {
            efficiency: 3,
            haste: 2,
            ..diamond
        };
        // (8 + 10) * 1.4 / 1.25 / 30.
        assert_eq!(full(BlockState::TERRACOTTA, better), 2);
        let swimming = Digger {
            head_in_water: true,
            on_ground: false,
            ..shears
        };
        assert_eq!(full(BlockState::WHITE_WOOL, swimming), 120);
        assert_eq!(ticks(progress(BlockState::TNT, hand, 0.2), 0.7), 0);
    }
}
