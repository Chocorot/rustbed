//! From the names and data of any release since 1.18 to the blocks of 1.20.1,
//! which the game speaks.

use valence::nbt::{compound, Compound, List, Value};
use valence::prelude::*;

use super::nbt::{child, compounds, int, string};

/// The same blocks under the names that they have since.
const SAME: &[(&str, &str)] = &[("short_grass", "grass"), ("iron_chain", "chain")];

/// Blocks whose likeness no rule below would find.
const RENAMED: &[(&str, &str)] = &[
    ("tall_dry_grass", "dead_bush"),
    ("short_dry_grass", "dead_bush"),
    ("leaf_litter", "air"),
    ("bush", "fern"),
    ("firefly_bush", "fern"),
    ("red_shrub", "dead_bush"),
    ("wildflowers", "dandelion"),
    ("golden_dandelion", "dandelion"),
    ("open_eyeblossom", "oxeye_daisy"),
    ("closed_eyeblossom", "azure_bluet"),
    ("cactus_flower", "poppy"),
    ("shelf_mushroom", "air"),
    ("resin_clump", "air"),
    ("copper_torch", "torch"),
    ("copper_wall_torch", "wall_torch"),
    ("crafter", "crafting_table"),
    ("trial_spawner", "spawner"),
    ("vault", "spawner"),
    ("heavy_core", "polished_andesite"),
    ("dried_ghast", "bone_block"),
    ("creaking_heart", "stripped_oak_log"),
    ("pale_hanging_moss", "air"),
    ("pale_moss_block", "moss_block"),
    ("pale_moss_carpet", "moss_carpet"),
    ("resin_block", "orange_terracotta"),
    ("cinnabar", "red_terracotta"),
    ("sulfur", "yellow_terracotta"),
    ("potent_sulfur", "yellow_terracotta"),
    ("sulfur_spike", "pointed_dripstone"),
    ("icicle", "pointed_dripstone"),
    ("ice_crystal", "packed_ice"),
    ("brittle_ice", "ice"),
    ("straw_bed", "yellow_bed"),
];

/// Parts of names that stand for a family of blocks that 1.20.1 has.
const FAMILIES: &[(&str, &str)] = &[
    ("waxed_", ""),
    ("pale_oak", "birch"),
    ("poplar", "birch"),
    ("resin_brick", "brick"),
    ("tuff_brick", "stone_brick"),
    ("polished_tuff", "polished_andesite"),
    ("chiseled_tuff", "chiseled_stone_bricks"),
    ("tuff", "andesite"),
    ("polished_calcite_brick", "quartz"),
    ("polished_calcite", "quartz"),
    ("calcite", "quartz"),
    ("cinnabar_brick", "red_nether_brick"),
    ("polished_cinnabar", "red_sandstone"),
    ("cinnabar", "red_sandstone"),
    ("sulfur_brick", "sandstone"),
    ("polished_sulfur", "smooth_sandstone"),
    ("sulfur", "sandstone"),
    ("packed_ice_brick", "prismarine_brick"),
    ("snow_brick", "quartz"),
    ("copper_bulb", "redstone_lamp"),
    ("copper_grate", "iron_bars"),
    ("copper_bars", "iron_bars"),
    ("copper_chain", "chain"),
    ("copper_door", "iron_door"),
    ("copper_trapdoor", "iron_trapdoor"),
    ("copper_chest", "chest"),
    ("copper_lantern", "lantern"),
    ("copper_golem_statue", "cut_copper"),
    ("chiseled_copper", "cut_copper"),
    ("lightning_rod", "lightning_rod"),
    ("_shelf", "_planks"),
];

/// What to use for a shape when nothing else fits.
const SHAPES: &[(&str, &str)] = &[
    ("_stairs", "stone_brick_stairs"),
    ("_slab", "stone_brick_slab"),
    ("_wall_hanging_sign", "air"),
    ("_hanging_sign", "air"),
    ("_wall_sign", "oak_wall_sign"),
    ("_sign", "oak_sign"),
    ("_wall", "cobblestone_wall"),
    ("_fence_gate", "oak_fence_gate"),
    ("_fence", "oak_fence"),
    ("_trapdoor", "oak_trapdoor"),
    ("_door", "oak_door"),
    ("_button", "stone_button"),
    ("_pressure_plate", "stone_pressure_plate"),
    ("_leaves", "oak_leaves"),
    ("_log", "oak_log"),
    ("_wood", "oak_wood"),
    ("_planks", "oak_planks"),
    ("_sapling", "oak_sapling"),
    ("_carpet", "white_carpet"),
];

/// The block for a name that this server does not know.
fn similar(name: &str) -> &'static str {
    if let Some((_, known)) = RENAMED.iter().find(|(new, _)| *new == name) {
        return known;
    }
    if name.starts_with("potted_") {
        return "flower_pot";
    }
    // Coloured slabs and stairs of concrete and wool.
    for (suffix, pale, dark) in [
        ("_slab", "quartz_slab", "nether_brick_slab"),
        ("_stairs", "quartz_stairs", "nether_brick_stairs"),
    ] {
        let colored = name
            .strip_suffix(suffix)
            .and_then(|n| n.strip_suffix("_concrete").or(n.strip_suffix("_wool")));
        if let Some(color) = colored {
            let is_dark = ["black", "gray", "brown", "blue", "purple"].contains(&color);
            return if is_dark { dark } else { pale };
        }
    }
    let mut renamed = name.to_owned();
    for (part, family) in FAMILIES {
        renamed = renamed.replace(part, family);
        if let Some(kind) = BlockKind::from_str(&renamed) {
            return kind.to_str();
        }
    }
    SHAPES
        .iter()
        .find(|(shape, _)| name.ends_with(shape))
        .map_or("stone", |(_, block)| block)
}

/// A block by its name, with the properties that it takes. The second value
/// names the stand-in if the block is unknown.
pub fn block<'a>(
    name: &str,
    properties: impl Iterator<Item = (&'a str, &'a str)>,
) -> (BlockState, Option<&'static str>) {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let same = SAME.iter().find(|(new, _)| *new == name);
    let name = same.map_or(name, |(_, old)| *old);
    let (kind, stand_in) = match BlockKind::from_str(name) {
        Some(kind) => (kind, None),
        None => {
            let other = similar(name);
            let kind = BlockKind::from_str(other).unwrap_or(BlockKind::Stone);
            (kind, Some(other))
        }
    };
    let mut state = kind.to_state();
    for (key, value) in properties {
        if let (Some(key), Some(value)) = (PropName::from_str(key), PropValue::from_str(value)) {
            state = state.set(key, value);
        }
    }
    (state, stand_in)
}

/// Whether a block is a sign, standing or on a wall.
pub fn is_sign(state: BlockState) -> bool {
    let name = state.to_kind().to_str();
    name.ends_with("_sign") && !name.ends_with("hanging_sign")
}

/// Where a sign's writing looks: 0 is south, 90 west.
pub fn sign_yaw(state: BlockState) -> f32 {
    if let Some(rotation) = state.get(PropName::Rotation) {
        let turns: f32 = rotation.to_str().parse().unwrap_or(0.0);
        return turns * 22.5;
    }
    match state.get(PropName::Facing) {
        Some(PropValue::West) => 90.0,
        Some(PropValue::North) => 180.0,
        Some(PropValue::East) => 270.0,
        _ => 0.0,
    }
}

/// The first data version of 1.21.5.
const PLAIN_TEXT: i64 = 4325;

/// The words of a text, whatever form a release stored it in: plain, JSON in a
/// string (up to 1.21.4), or NBT (since 1.21.5).
pub fn text(value: &Value) -> String {
    let mut out = String::new();
    match value {
        Value::String(string) => match serde_json::from_str(string) {
            Ok(json) => json_text(&json, &mut out, 0),
            Err(_) => out.push_str(string),
        },
        Value::Compound(compound) => compound_text(compound, &mut out, 0),
        _ => {}
    }
    out
}

const TEXT_DEPTH: usize = 16;
const TEXT_LENGTH: usize = 256;

fn json_text(json: &serde_json::Value, out: &mut String, depth: usize) {
    if depth > TEXT_DEPTH || out.len() > TEXT_LENGTH {
        return;
    }
    match json {
        serde_json::Value::String(string) => out.push_str(string),
        serde_json::Value::Array(parts) => {
            for part in parts {
                json_text(part, out, depth + 1);
            }
        }
        serde_json::Value::Object(object) => {
            for key in ["text", "", "extra"] {
                if let Some(part) = object.get(key) {
                    json_text(part, out, depth + 1);
                }
            }
        }
        // `[1]` in a sign is what it says.
        serde_json::Value::Number(number) => out.push_str(&number.to_string()),
        serde_json::Value::Bool(flag) => out.push_str(&flag.to_string()),
        serde_json::Value::Null => {}
    }
}

fn compound_text(compound: &Compound, out: &mut String, depth: usize) {
    if depth > TEXT_DEPTH || out.len() > TEXT_LENGTH {
        return;
    }
    for key in ["text", ""] {
        if let Some(part) = string(compound, key) {
            out.push_str(part);
        }
    }
    match compound.get("extra") {
        Some(Value::List(List::Compound(parts))) => {
            for part in parts {
                compound_text(part, out, depth + 1);
            }
        }
        Some(Value::List(List::String(parts))) => {
            out.extend(parts.iter().take(TEXT_LENGTH).map(String::as_str));
        }
        _ => {}
    }
}

/// The front of a sign's data: `front_text` since 1.20, `Text1` to `Text4`
/// before.
pub fn sign_lines(data: &Compound, data_version: i64) -> [String; 4] {
    // Since 1.21.5 a string is the words themselves, even if it looks like JSON.
    let string = |message: &str| {
        if data_version >= PLAIN_TEXT {
            message.to_owned()
        } else {
            text(&Value::String(message.to_owned()))
        }
    };
    let mut lines: [String; 4] = Default::default();
    match child(data, "front_text").and_then(|front| front.get("messages")) {
        Some(Value::List(List::String(messages))) => {
            for (line, message) in lines.iter_mut().zip(messages) {
                *line = string(message);
            }
        }
        Some(Value::List(List::Compound(messages))) => {
            for (line, message) in lines.iter_mut().zip(messages) {
                compound_text(message, line, 0);
            }
        }
        _ => {
            for (number, line) in lines.iter_mut().enumerate() {
                if let Some(value) = data.get(format!("Text{}", number + 1).as_str()) {
                    *line = text(value);
                }
            }
        }
    }
    lines.map(|line| line.trim().to_owned())
}

/// Banner patterns by their name since 1.20.5, with the code before it.
const PATTERNS: &[(&str, &str)] = &[
    ("base", "b"),
    ("square_bottom_left", "bl"),
    ("square_bottom_right", "br"),
    ("square_top_left", "tl"),
    ("square_top_right", "tr"),
    ("stripe_bottom", "bs"),
    ("stripe_top", "ts"),
    ("stripe_left", "ls"),
    ("stripe_right", "rs"),
    ("stripe_center", "cs"),
    ("stripe_middle", "ms"),
    ("stripe_downright", "drs"),
    ("stripe_downleft", "dls"),
    ("small_stripes", "ss"),
    ("cross", "cr"),
    ("straight_cross", "sc"),
    ("triangle_bottom", "bt"),
    ("triangle_top", "tt"),
    ("triangles_bottom", "bts"),
    ("triangles_top", "tts"),
    ("diagonal_left", "ld"),
    ("diagonal_up_right", "rd"),
    ("diagonal_up_left", "lud"),
    ("diagonal_right", "rud"),
    ("circle", "mc"),
    ("rhombus", "mr"),
    ("half_vertical", "vh"),
    ("half_horizontal", "hh"),
    ("half_vertical_right", "vhr"),
    ("half_horizontal_bottom", "hhb"),
    ("border", "bo"),
    ("curly_border", "cbo"),
    ("creeper", "cre"),
    ("gradient", "gra"),
    ("gradient_up", "gru"),
    ("bricks", "bri"),
    ("skull", "sku"),
    ("flower", "flo"),
    ("mojang", "moj"),
    ("globe", "glb"),
    ("piglin", "pig"),
];

const COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

fn banner(data: &Compound) -> Option<Compound> {
    if let Some(patterns @ Value::List(_)) = data.get("Patterns") {
        return Some(compound! { "Patterns" => patterns.clone() });
    }
    let patterns: Vec<Compound> = compounds(data, "patterns")
        .iter()
        .take(16)
        .filter_map(|pattern| {
            let name = string(pattern, "pattern")?;
            let name = name.strip_prefix("minecraft:").unwrap_or(name);
            let (_, code) = PATTERNS.iter().find(|(known, _)| *known == name)?;
            let color = string(pattern, "color")?;
            let color = COLORS.iter().position(|known| *known == color)?;
            Some(compound! { "Pattern" => *code, "Color" => color as i32 })
        })
        .collect();
    (!patterns.is_empty()).then(|| compound! { "Patterns" => List::Compound(patterns) })
}

/// The face of a player's head.
fn skull(data: &Compound) -> Option<Compound> {
    if let Some(owner) = child(data, "SkullOwner") {
        return Some(compound! { "SkullOwner" => owner.clone() });
    }
    let profile = child(data, "profile")?;
    let textures: Vec<Compound> = compounds(profile, "properties")
        .iter()
        .filter(|property| string(property, "name") == Some("textures"))
        .filter_map(|property| {
            let mut texture = compound! { "Value" => string(property, "value")? };
            if let Some(signature) = string(property, "signature") {
                texture.insert("Signature", signature);
            }
            Some(texture)
        })
        .take(1)
        .collect();
    let mut owner = Compound::new();
    if let Some(id @ Value::IntArray(_)) = profile.get("id") {
        owner.insert("Id", id.clone());
    }
    if let Some(name) = string(profile, "name") {
        owner.insert("Name", name);
    }
    if !textures.is_empty() {
        let properties = compound! { "textures" => List::Compound(textures) };
        owner.insert("Properties", properties);
    }
    Some(compound! { "SkullOwner" => owner })
}

/// One side of a sign, in the form that 1.20.1 reads.
fn side(lines: &[String; 4], data: &Compound) -> Compound {
    let messages = lines
        .iter()
        .map(|line| serde_json::json!({ "text": line }).to_string())
        .collect();
    let color = child(data, "front_text")
        .and_then(|front| string(front, "color"))
        .or_else(|| string(data, "Color"))
        .unwrap_or("black");
    let glowing = child(data, "front_text")
        .and_then(|front| int(front, "has_glowing_text"))
        .or_else(|| int(data, "GlowingText"))
        .unwrap_or(0);
    compound! {
        "messages" => List::String(messages),
        "color" => color,
        "has_glowing_text" => Value::Byte(i8::from(glowing != 0)),
    }
}

/// What a block entity keeps for players to see, in the form of 1.20.1. What a
/// container holds is left out.
pub fn block_entity(state: BlockState, data: &Compound, data_version: i64) -> Option<Compound> {
    let name = state.to_kind().to_str();
    if name.ends_with("_sign") {
        let empty: [String; 4] = Default::default();
        Some(compound! {
            "front_text" => side(&sign_lines(data, data_version), data),
            "back_text" => side(&empty, data),
            "is_waxed" => Value::Byte(1),
        })
    } else if name.ends_with("banner") {
        banner(data)
    } else if name.ends_with("_head") || name.ends_with("_skull") {
        skull(data)
    } else {
        None
    }
}
