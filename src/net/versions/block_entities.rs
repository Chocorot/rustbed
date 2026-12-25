//! What a chunk tells a client about signs, heads, banners and the other blocks
//! that carry data. The game keeps them in the form of 1.20.1; each release
//! wants its own type number and its own keys.

use anyhow::{bail, Result};
use serde_json::Value as Json;
use valence::nbt::{Compound, List, Value};
use valence::prelude::*;
use valence::protocol::packets::play::ChunkDataS2c;
use valence::protocol::{Encode, PacketEncoder};

use super::super::legacy::world::block_position;
use super::super::palette::Palette;
use super::super::write;
use super::table::*;

const SECTION_HEIGHT: usize = 16;
/// The overworld of 1.20.1 starts this far below zero.
const DEPTH: i32 = 64;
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
/// Banner patterns: the code of old releases and the name since 1.20.5.
const PATTERNS: [(&str, &str); 41] = [
    ("b", "base"),
    ("bl", "square_bottom_left"),
    ("br", "square_bottom_right"),
    ("tl", "square_top_left"),
    ("tr", "square_top_right"),
    ("bs", "stripe_bottom"),
    ("ts", "stripe_top"),
    ("ls", "stripe_left"),
    ("rs", "stripe_right"),
    ("cs", "stripe_center"),
    ("ms", "stripe_middle"),
    ("drs", "stripe_downright"),
    ("dls", "stripe_downleft"),
    ("ss", "small_stripes"),
    ("cr", "cross"),
    ("sc", "straight_cross"),
    ("bt", "triangle_bottom"),
    ("tt", "triangle_top"),
    ("bts", "triangles_bottom"),
    ("tts", "triangles_top"),
    ("ld", "diagonal_left"),
    ("rd", "diagonal_up_right"),
    ("lud", "diagonal_up_left"),
    ("rud", "diagonal_right"),
    ("mc", "circle"),
    ("mr", "rhombus"),
    ("vh", "half_vertical"),
    ("hh", "half_horizontal"),
    ("vhr", "half_vertical_right"),
    ("hhb", "half_horizontal_bottom"),
    ("bo", "border"),
    ("cbo", "curly_border"),
    ("cre", "creeper"),
    ("gra", "gradient"),
    ("gru", "gradient_up"),
    ("bri", "bricks"),
    ("sku", "skull"),
    ("flo", "flower"),
    ("moj", "mojang"),
    ("glb", "globe"),
    ("pig", "piglin"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::net) enum Kind {
    Bed,
    Sign,
    HangingSign,
    Banner,
    Skull,
    Chest,
    TrappedChest,
    EnderChest,
    Furnace,
    EnchantingTable,
}

/// One block entity of a chunk, with the block it belongs to.
pub(in crate::net) struct Found<'a> {
    pub position: BlockPos,
    pub packed_xz: i8,
    pub kind: Kind,
    block: BlockState,
    data: &'a Compound,
}

fn kind_of(block: BlockKind) -> Option<Kind> {
    let name = block.to_str();
    Some(match name {
        "chest" => Kind::Chest,
        "trapped_chest" => Kind::TrappedChest,
        "ender_chest" => Kind::EnderChest,
        "furnace" => Kind::Furnace,
        "enchanting_table" => Kind::EnchantingTable,
        _ if name.ends_with("_bed") => Kind::Bed,
        _ if name.ends_with("_hanging_sign") => Kind::HangingSign,
        _ if name.ends_with("_sign") => Kind::Sign,
        _ if name.ends_with("banner") => Kind::Banner,
        _ if name.ends_with("_head") && name != "piston_head" => Kind::Skull,
        _ if name.ends_with("_skull") => Kind::Skull,
        _ => return None,
    })
}

/// The block entities of a chunk that some client needs to hear of. Clients
/// draw all others without their data. `sections` start at the bottom.
pub(in crate::net) fn find<'a>(
    packet: &'a ChunkDataS2c<'_>,
    sections: &[&Palette],
) -> Result<Vec<Found<'a>>> {
    let mut found = Vec::new();
    for entity in packet.block_entities.iter() {
        let height = usize::try_from(i32::from(entity.y) + DEPTH).unwrap_or(usize::MAX);
        let Some(states) = sections.get(height / SECTION_HEIGHT) else {
            continue;
        };
        let (x, z) = (entity.packed_xz as u8 >> 4, entity.packed_xz as u8 & 15);
        let index = (height % SECTION_HEIGHT) * 256 + usize::from(z) * 16 + usize::from(x);
        let state = u16::try_from(states.at(index)?).ok();
        let Some(block) = state.and_then(BlockState::from_raw) else {
            continue;
        };
        let Some(kind) = kind_of(block.to_kind()) else {
            continue;
        };
        found.push(Found {
            position: BlockPos::new(
                packet.pos.x * 16 + i32::from(x),
                i32::from(entity.y),
                packet.pos.z * 16 + i32::from(z),
            ),
            packed_xz: entity.packed_xz,
            kind,
            block,
            data: &entity.data,
        });
    }
    Ok(found)
}

/// The number in `minecraft:block_entity_type`, from 1.18 on. Hanging signs
/// came in 1.19.3 and creaking hearts in 1.21.2, each moving the later ones.
pub(in crate::net) fn type_id(table: &Table, kind: Kind) -> Option<i32> {
    let shift = match table.protocol {
        ..V1_19_3 => 0,
        V1_19_3..V1_21_2 => 1,
        _ => 2,
    };
    Some(match kind {
        Kind::Furnace => 0,
        Kind::Chest => 1,
        Kind::TrappedChest => 2,
        Kind::EnderChest => 3,
        Kind::Sign => 7,
        // Releases without them show a standing or wall sign instead.
        Kind::HangingSign if table.protocol < V1_19_3 => 7,
        Kind::HangingSign => 8,
        Kind::EnchantingTable => 11 + shift,
        Kind::Skull => 14 + shift,
        Kind::Banner => 18 + shift,
        // 26.2 draws beds as ordinary blocks.
        Kind::Bed if table.bed_entity < 0 => return None,
        Kind::Bed => table.bed_entity,
    })
}

/// The data of a block entity, without its name and position.
pub(in crate::net) fn data(protocol: i32, found: &Found) -> Compound {
    match found.kind {
        Kind::Sign | Kind::HangingSign => sign(protocol, found.data),
        Kind::Banner => banner(protocol, found.block.to_kind(), found.data),
        Kind::Skull => skull(protocol, found.block, found.data),
        // Before 1.13 one block stands for every bed.
        Kind::Bed if protocol < V1_13 => {
            let mut data = Compound::new();
            data.insert("color", bed_color(found.block.to_kind()));
            data
        }
        _ => Compound::new(),
    }
}

/// The block entity as releases before 1.18 read it, or nothing for one they
/// draw without data. Names changed in 1.11.
pub(in crate::net) fn old_data(protocol: i32, found: &Found) -> Option<Compound> {
    let (id, old_id) = match found.kind {
        Kind::Sign | Kind::HangingSign => ("minecraft:sign", "Sign"),
        Kind::Banner => ("minecraft:banner", "Banner"),
        Kind::Skull => ("minecraft:skull", "Skull"),
        // Colored beds became block entities in 1.12.
        Kind::Bed if protocol >= V1_12 => ("minecraft:bed", "minecraft:bed"),
        _ => return None,
    };
    let mut data = data(protocol, found);
    data.insert("id", if protocol < V1_11 { old_id } else { id });
    data.insert("x", found.position.x);
    data.insert("y", found.position.y);
    data.insert("z", found.position.z);
    Some(data)
}

/// Signs, heads and banners for releases whose chunks carry no block entities.
pub(in crate::net) fn send_old(
    protocol: i32,
    found: &Found,
    encoder: &mut PacketEncoder,
) -> Result<()> {
    let (sign, update) = if protocol < V1_9 {
        (0x33, 0x35)
    } else {
        (0x46, 0x09)
    };
    let action: u8 = match found.kind {
        Kind::Sign | Kind::HangingSign => {
            let data = data(V1_9, found);
            return write(encoder, sign, |out| {
                block_position(found.position, out)?;
                for number in 1..=4 {
                    let line = data.get(format!("Text{number}").as_str());
                    let Some(Value::String(line)) = line else {
                        bail!("a sign without its lines");
                    };
                    line.as_str().encode(&mut *out)?;
                }
                Ok(())
            });
        }
        Kind::Skull => 4,
        Kind::Banner => 6,
        _ => return Ok(()),
    };
    let Some(data) = old_data(protocol, found) else {
        return Ok(());
    };
    write(encoder, update, |out| {
        block_position(found.position, out)?;
        action.encode(&mut *out)?;
        data.encode(out)
    })
}

fn child<'a>(data: &'a Compound, key: &str) -> Option<&'a Compound> {
    match data.get(key) {
        Some(Value::Compound(child)) => Some(child),
        _ => None,
    }
}

/// The four lines of a side of a sign, each a chat component in JSON.
fn side_lines(data: &Compound, side: &str) -> [String; 4] {
    let mut lines: [String; 4] = std::array::from_fn(|_| r#"{"text":""}"#.to_owned());
    if let Some(Value::List(List::String(messages))) =
        child(data, side).and_then(|side| side.get("messages"))
    {
        for (line, message) in lines.iter_mut().zip(messages) {
            line.clone_from(message);
        }
    }
    lines
}

/// The front of a sign, which is all that releases before 1.20 have.
pub(in crate::net) fn sign_lines(data: &Compound) -> [String; 4] {
    side_lines(data, "front_text")
}

/// The words of a chat component in JSON.
fn words(json: &str) -> String {
    let parsed = serde_json::from_str::<Json>(json).ok();
    let words = parsed.as_ref().and_then(|value| match value {
        Json::String(words) => Some(words.as_str()),
        value => value.get("text")?.as_str(),
    });
    words.unwrap_or(json).to_owned()
}

fn sign(protocol: i32, data: &Compound) -> Compound {
    let mut out = Compound::new();
    if protocol >= V1_20 {
        out = data.clone();
        // 1.21.5 reads a string as the words themselves, not as JSON.
        if protocol >= V1_21_5 {
            for side in ["front_text", "back_text"] {
                let lines = side_lines(data, side).map(|line| words(&line));
                if let Some(Value::Compound(text)) = out.get_mut(side) {
                    text.insert("messages", List::String(lines.into()));
                }
            }
        }
        return out;
    }
    for (number, line) in sign_lines(data).into_iter().enumerate() {
        out.insert(format!("Text{}", number + 1), line);
    }
    if let Some(front) = child(data, "front_text") {
        if let Some(color) = front.get("color") {
            out.insert("Color", color.clone());
        }
        if let Some(glowing) = front.get("has_glowing_text") {
            out.insert("GlowingText", glowing.clone());
        }
    }
    out
}

fn color_index(name: &str) -> Option<i32> {
    let index = COLORS.iter().position(|color| *color == name)?;
    Some(index as i32)
}

/// The number of a bed's color before 1.13.
fn bed_color(bed: BlockKind) -> i32 {
    color_index(bed.to_str().trim_end_matches("_bed")).unwrap_or(14)
}

/// Patterns that a release lacks are left out: old clients fail on them.
fn has_pattern(protocol: i32, code: &str) -> bool {
    match code {
        "glb" => protocol >= V1_14,
        "pig" => protocol >= V1_16,
        _ => PATTERNS.iter().any(|(known, _)| *known == code),
    }
}

fn banner(protocol: i32, kind: BlockKind, data: &Compound) -> Compound {
    // Before 1.13 the dyes count from black, the other way round.
    let dye = |color: i32| if protocol < V1_13 { 15 - color } else { color };
    let mut patterns = Vec::new();
    if let Some(Value::List(List::Compound(kept))) = data.get("Patterns") {
        for layer in kept {
            let (Some(Value::String(code)), Some(&Value::Int(color))) =
                (layer.get("Pattern"), layer.get("Color"))
            else {
                continue;
            };
            let name = PATTERNS.iter().find(|(known, _)| known == code);
            let Some((_, name)) = name.filter(|_| has_pattern(protocol, code)) else {
                continue;
            };
            let mut out = Compound::new();
            if protocol >= V1_20_5 {
                let Some(color) = usize::try_from(color).ok().and_then(|c| COLORS.get(c)) else {
                    continue;
                };
                out.insert("pattern", format!("minecraft:{name}"));
                out.insert("color", *color);
            } else {
                out.insert("Pattern", code.clone());
                out.insert("Color", dye(color.clamp(0, 15)));
            }
            patterns.push(out);
        }
    }
    let mut out = Compound::new();
    if !patterns.is_empty() {
        let key = if protocol >= V1_20_5 {
            "patterns"
        } else {
            "Patterns"
        };
        out.insert(key, List::Compound(patterns));
    }
    // Before 1.13 the cloth's color is data, not part of the block.
    if protocol < V1_13 {
        let name = kind.to_str().trim_end_matches("_banner");
        let color = color_index(name.trim_end_matches("_wall")).unwrap_or(0);
        out.insert("Base", dye(color));
    }
    out
}

/// A player's UUID as text, the only form before 1.16.
fn uuid(parts: &[i32]) -> Option<String> {
    let &[a, b, c, d] = parts else {
        return None;
    };
    let [b, c] = [b as u32, c as u32];
    Some(format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:04x}{:08x}",
        a as u32,
        b >> 16,
        b & 0xffff,
        c >> 16,
        c & 0xffff,
        d as u32
    ))
}

/// The face of a player's head, under the key and in the form of the release.
fn face(protocol: i32, owner: &Compound) -> Option<(&'static str, Compound)> {
    let id = match owner.get("Id") {
        Some(Value::IntArray(id)) => Some(id),
        _ => None,
    };
    let name = match owner.get("Name") {
        Some(Value::String(name)) => Some(name),
        _ => None,
    };
    let textures = child(owner, "Properties").and_then(|all| all.get("textures"));
    let mut out = Compound::new();
    if protocol >= V1_20_5 {
        if let Some(id) = id {
            out.insert("id", Value::IntArray(id.clone()));
        }
        if let Some(name) = name {
            out.insert("name", name.clone());
        }
        if let Some(Value::List(List::Compound(textures))) = textures {
            let properties = textures.iter().filter_map(|texture| {
                let mut property = Compound::new();
                property.insert("name", "textures");
                property.insert("value", texture.get("Value")?.clone());
                if let Some(signature) = texture.get("Signature") {
                    property.insert("signature", signature.clone());
                }
                Some(property)
            });
            out.insert("properties", List::Compound(properties.collect()));
        }
        return (!out.is_empty()).then_some(("profile", out));
    }
    out = owner.clone();
    // An owner with neither id nor name breaks clients before 1.20.2.
    if id.is_none() && name.is_none() {
        out.insert("Id", Value::IntArray(vec![0; 4]));
    }
    if protocol < V1_16 {
        let id = id.and_then(|id| uuid(id)).or_else(|| uuid(&[0; 4]))?;
        out.insert("Id", id);
        return Some(("Owner", out));
    }
    Some(("SkullOwner", out))
}

fn skull(protocol: i32, block: BlockState, data: &Compound) -> Compound {
    let mut out = Compound::new();
    if let Some((key, owner)) = child(data, "SkullOwner").and_then(|owner| face(protocol, owner)) {
        out.insert(key, owner);
    }
    // Before 1.13 one block stands for every head.
    if protocol < V1_13 {
        let name = block.to_kind().to_str();
        let kind: i8 = match name.trim_end_matches("_head").trim_end_matches("_skull") {
            "wither_skeleton" | "wither_skeleton_wall" => 1,
            "zombie" | "zombie_wall" => 2,
            "player" | "player_wall" => 3,
            "creeper" | "creeper_wall" => 4,
            // 1.8 has no dragon head.
            "dragon" | "dragon_wall" if protocol >= V1_9 => 5,
            _ => 0,
        };
        let turned = block.get(PropName::Rotation);
        let turned = turned.and_then(|value| value.to_str().parse::<i8>().ok());
        out.insert("SkullType", kind);
        out.insert("Rot", turned.unwrap_or(0));
    }
    out
}
