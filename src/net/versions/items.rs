//! Item stacks. The game writes the NBT of 1.20.1: `display` with a name, lore
//! and leather color, `Enchantments`, `HideFlags`, `Unbreakable`, `Potion`,
//! `CustomPotionColor`, `CustomPotionEffects` and `SkullOwner`. Releases until
//! 1.20.4 get that tag with the few changes they need, later ones get the same
//! things as components.

use anyhow::Result;
use valence::nbt::{Compound, List, Value};
use valence::prelude::*;
use valence::protocol::status_effects::StatusEffect;
use valence::protocol::{Encode, VarInt};

use super::super::palette::{ENCHANTMENTS, POTIONS};
use super::table::*;

pub(super) fn stack(table: &Table, item: &ItemStack, out: &mut Vec<u8>) -> Result<()> {
    let protocol = table.protocol;
    // 1.8 has no shields, and nothing that looks like one in a slot.
    let empty = item.is_empty() || (protocol == V1_8 && item.item == ItemKind::Shield);
    if protocol >= V1_20_5 {
        if empty {
            return VarInt(0).encode(out);
        }
        return components(table, item, out);
    }
    let id = table.item(item.item);
    if protocol < V1_13_2 {
        // An ID of -1 is an empty slot.
        if empty {
            return (-1i16).encode(out);
        }
        let numbered = protocol < V1_13;
        ((if numbered { id >> 16 } else { id }) as i16).encode(&mut *out)?;
    } else {
        (!empty).encode(&mut *out)?;
        if empty {
            return Ok(());
        }
        VarInt(id).encode(&mut *out)?;
    }
    item.count.encode(&mut *out)?;
    if protocol < V1_13 {
        damage(table, item, id as i16).encode(&mut *out)?;
    }
    match &item.nbt {
        None => 0u8.encode(out),
        Some(nbt) => {
            let nbt = tag(protocol, nbt);
            if protocol >= V1_20_2 {
                super::config::encode_nbt(&nbt, out)
            } else {
                nbt.encode(out)
            }
        }
    }
}

/// Before 1.13 the damage value picks the color of wool and the like, and on
/// 1.8 also what a potion does.
fn damage(table: &Table, item: &ItemStack, numbered: i16) -> i16 {
    // Beds have colors since 1.12. Before, one with a color has no picture.
    if table.protocol < V1_12 && item.item.to_str().ends_with("_bed") {
        return 0;
    }
    let splash = matches!(
        item.item,
        ItemKind::SplashPotion | ItemKind::LingeringPotion
    );
    if table.protocol != V1_8 || !(splash || item.item == ItemKind::Potion) {
        return numbered;
    }
    let potion = item.nbt.as_ref().and_then(|nbt| text_of(nbt, "Potion"));
    let potion = potion.map_or("", strip);
    let name = potion
        .strip_prefix("long_")
        .or_else(|| potion.strip_prefix("strong_"));
    let custom = item.nbt.as_ref().and_then(|nbt| {
        effects(nbt)
            .first()
            .map(|(id, amplifier, _)| (*id, *amplifier > 0))
    });
    let effect = match name.unwrap_or(potion) {
        "regeneration" => Some(10),
        "swiftness" => Some(1),
        "fire_resistance" => Some(12),
        "poison" => Some(19),
        "healing" => Some(6),
        "night_vision" => Some(16),
        "weakness" => Some(18),
        "strength" => Some(5),
        "slowness" => Some(2),
        "leaping" => Some(8),
        "harming" => Some(7),
        "water_breathing" => Some(13),
        "invisibility" => Some(14),
        _ => None,
    };
    let effect = effect.map(|id| (id, potion.starts_with("strong_")));
    let Some((effect, strong)) = effect.or(custom) else {
        return if splash { 16384 } else { 0 };
    };
    let color = match effect {
        10 => 1,
        1 => 2,
        12 => 3,
        19 => 4,
        6 => 5,
        16 => 6,
        18 => 8,
        5 => 9,
        2 => 10,
        8 => 11,
        7 => 12,
        13 => 13,
        14 => 14,
        _ => 0,
    };
    let base = if splash { 16384 } else { 8192 };
    let level = if strong { 32 } else { 0 };
    let long = if potion.starts_with("long_") { 64 } else { 0 };
    base | level | long | color
}

/// The tag as a release before 1.20.5 reads it.
fn tag(protocol: i32, nbt: &Compound) -> Compound {
    let mut nbt = nbt.clone();
    if let Some(Value::Compound(display)) = nbt.get_mut("display") {
        if let Some(Value::String(name)) = display.get_mut("Name") {
            *name = label(protocol, name, V1_13);
        }
        if let Some(Value::List(List::String(lines))) = display.get_mut("Lore") {
            // Lore only became JSON in 1.14, a release after names did.
            for line in lines {
                *line = label(protocol, line, V1_14);
            }
        }
    }
    if protocol < V1_13 {
        numbered_enchantments(protocol, &mut nbt);
    }
    if protocol < V1_16 {
        if let Some(Value::Compound(owner)) = nbt.get_mut("SkullOwner") {
            if let Some(id) = owner.get("Id").and_then(uuid) {
                owner.insert("Id", id.to_string());
            }
        }
    }
    if protocol >= V1_20_2 {
        let effects: Vec<_> = effects(&nbt)
            .into_iter()
            .filter_map(|(id, amplifier, duration)| {
                let mut effect = Compound::<String>::new();
                effect.insert("id", effect_name(id)?);
                effect.insert("amplifier", amplifier);
                effect.insert("duration", duration);
                Some(effect)
            })
            .collect();
        if nbt.remove("CustomPotionEffects").is_some() && !effects.is_empty() {
            nbt.insert("custom_potion_effects", List::Compound(effects));
        }
    }
    nbt
}

/// A name or lore line in the form of a release: JSON from `json` on, and
/// formatting codes before that.
fn label(protocol: i32, value: &str, json: i32) -> String {
    let Ok(text) = serde_json::from_str::<Text>(value) else {
        return value.to_owned();
    };
    if protocol < json {
        return text.to_legacy_lossy();
    }
    if protocol < V1_16 && value.contains("\"color\":\"#") {
        let text = Text::text(text.to_legacy_lossy());
        return serde_json::to_string(&text).unwrap_or_else(|_| value.to_owned());
    }
    value.to_owned()
}

/// 1.13 replaced the numbers of enchantments with names.
fn numbered_enchantments(protocol: i32, nbt: &mut Compound) {
    let listed = enchantments(nbt);
    if nbt.remove("Enchantments").is_none() {
        return;
    }
    let entries = listed
        .into_iter()
        .filter_map(|(index, level)| {
            let id: i16 = old_enchantment(ENCHANTMENTS[index])?;
            // Sweeping edge came in 1.11, curses and mending in 1.9 and 1.11.
            if protocol == V1_8 && matches!(id, 9 | 10 | 22 | 70 | 71) {
                return None;
            }
            let mut entry = Compound::<String>::new();
            entry.insert("id", id);
            entry.insert("lvl", level);
            Some(entry)
        })
        .collect();
    // An empty list still makes the item glint.
    nbt.insert("ench", List::Compound(entries));
}

fn old_enchantment(name: &str) -> Option<i16> {
    Some(match name {
        "protection" => 0,
        "fire_protection" => 1,
        "feather_falling" => 2,
        "blast_protection" => 3,
        "projectile_protection" => 4,
        "respiration" => 5,
        "aqua_affinity" => 6,
        "thorns" => 7,
        "depth_strider" => 8,
        "frost_walker" => 9,
        "binding_curse" => 10,
        "sharpness" => 16,
        "smite" => 17,
        "bane_of_arthropods" => 18,
        "knockback" => 19,
        "fire_aspect" => 20,
        "looting" => 21,
        "sweeping" => 22,
        "efficiency" => 32,
        "silk_touch" => 33,
        "unbreaking" => 34,
        "fortune" => 35,
        "power" => 48,
        "punch" => 49,
        "flame" => 50,
        "infinity" => 51,
        "luck_of_the_sea" => 61,
        "lure" => 62,
        "mending" => 70,
        "vanishing_curse" => 71,
        _ => return None,
    })
}

fn strip(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn number(value: &Value) -> Option<i32> {
    match value {
        Value::Byte(value) => Some((*value).into()),
        Value::Short(value) => Some((*value).into()),
        Value::Int(value) => Some(*value),
        Value::Long(value) => i32::try_from(*value).ok(),
        _ => None,
    }
}

fn integer(value: &Compound, key: &str) -> i32 {
    value.get(key).and_then(number).unwrap_or(0)
}

fn text_of<'a>(value: &'a Compound, key: &str) -> Option<&'a str> {
    match value.get(key) {
        Some(Value::String(text)) => Some(text),
        _ => None,
    }
}

fn compounds<'a>(value: &'a Compound, key: &str) -> &'a [Compound] {
    match value.get(key) {
        Some(Value::List(List::Compound(entries))) => entries,
        _ => &[],
    }
}

fn display(nbt: &Compound) -> Option<&Compound> {
    match nbt.get("display") {
        Some(Value::Compound(display)) => Some(display),
        _ => None,
    }
}

/// The enchantments as positions in `ENCHANTMENTS`, with their levels.
fn enchantments(nbt: &Compound) -> Vec<(usize, i16)> {
    compounds(nbt, "Enchantments")
        .iter()
        .filter_map(|entry| {
            let name = strip(text_of(entry, "id")?);
            let index = ENCHANTMENTS.iter().position(|known| *known == name)?;
            Some((index, integer(entry, "lvl") as i16))
        })
        .collect()
}

/// What clients from 1.21 on add to the speed of a tool, which older ones work
/// out from its Efficiency.
pub(super) fn digging(item: &ItemStack) -> f64 {
    let listed = item.nbt.as_ref().map(enchantments).unwrap_or_default();
    let level = listed
        .into_iter()
        .find(|(index, _)| ENCHANTMENTS[*index] == "efficiency")
        .map_or(0, |(_, level)| level);
    if level > 0 {
        f64::from(level).powi(2) + 1.0
    } else {
        0.0
    }
}

/// Custom potion effects: the 1.20.1 effect ID, amplifier, and ticks.
fn effects(nbt: &Compound) -> Vec<(i32, i8, i32)> {
    compounds(nbt, "CustomPotionEffects")
        .iter()
        .map(|entry| {
            let amplifier = integer(entry, "Amplifier") as i8;
            (integer(entry, "Id"), amplifier, integer(entry, "Duration"))
        })
        .collect()
}

fn effect_name(id: i32) -> Option<String> {
    let effect = StatusEffect::from_raw(u16::try_from(id).ok()?)?;
    Some(effect.name().as_str().to_owned())
}

fn uuid(value: &Value) -> Option<Uuid> {
    match value {
        Value::IntArray(parts) if parts.len() == 4 => {
            let bits = parts
                .iter()
                .fold(0u128, |bits, part| bits << 32 | u128::from(*part as u32));
            Some(Uuid::from_u128(bits))
        }
        Value::String(text) => Uuid::parse_str(text).ok(),
        _ => None,
    }
}

/// Positions in `Table::components`.
#[derive(Clone, Copy)]
enum Component {
    CustomName,
    Lore,
    Enchantments,
    Glint,
    DyedColor,
    PotionContents,
    Unbreakable,
    HideAdditional,
    TooltipDisplay,
    AttributeModifiers,
    Profile,
}

/// The components of one stack, leaving out those a release lacks.
struct Components<'a> {
    table: &'a Table,
    count: i32,
    data: Vec<u8>,
}

impl Components<'_> {
    fn id(&self, component: Component) -> Option<i32> {
        let id = self.table.components.get(component as usize);
        id.copied().filter(|id| *id >= 0)
    }

    fn add(
        &mut self,
        component: Component,
        body: impl FnOnce(&mut Vec<u8>) -> Result<()>,
    ) -> Result<()> {
        let Some(id) = self.id(component) else {
            return Ok(());
        };
        self.count += 1;
        VarInt(id).encode(&mut self.data)?;
        body(&mut self.data)
    }
}

fn components(table: &Table, item: &ItemStack, out: &mut Vec<u8>) -> Result<()> {
    let mut parts = Components {
        table,
        count: 0,
        data: Vec::new(),
    };
    if let Some(nbt) = &item.nbt {
        described(nbt, &mut parts)?;
    }
    VarInt(i32::from(item.count)).encode(&mut *out)?;
    VarInt(table.item(item.item)).encode(&mut *out)?;
    VarInt(parts.count).encode(&mut *out)?;
    VarInt(0).encode(&mut *out)?; // No removed components.
    out.extend_from_slice(&parts.data);
    Ok(())
}

fn described(nbt: &Compound, parts: &mut Components) -> Result<()> {
    let table = parts.table;
    let protocol = table.protocol;
    let hidden = integer(nbt, "HideFlags");
    let display = display(nbt);
    let parse =
        |json: &str| serde_json::from_str::<Text>(json).unwrap_or_else(|_| json.to_owned().into());
    if let Some(name) = display.and_then(|display| text_of(display, "Name")) {
        parts.add(Component::CustomName, |out| table.text(&parse(name), out))?;
    }

    let mut lore: Vec<Text> = Vec::new();
    let listed = enchantments(nbt);
    // Only 1.20.5 takes enchantments as data without a registry from the
    // server, so later releases read them as lines of lore.
    let as_lore = table.enchantments.is_empty();
    if as_lore && hidden & 1 == 0 {
        lore.extend(listed.iter().map(|&(index, level)| {
            let name = title(ENCHANTMENTS[index]);
            format!("{name} {}", roman(level))
                .color(Color::GRAY)
                .not_italic()
        }));
    }
    if let Some(Value::List(List::String(lines))) = display.and_then(|display| display.get("Lore"))
    {
        lore.extend(lines.iter().map(|line| parse(line)));
    }
    if !lore.is_empty() {
        parts.add(Component::Lore, |out| {
            VarInt(lore.len() as i32).encode(&mut *out)?;
            lore.iter().try_for_each(|line| table.text(line, out))
        })?;
    }

    if !as_lore && !listed.is_empty() {
        parts.add(Component::Enchantments, |out| {
            VarInt(listed.len() as i32).encode(&mut *out)?;
            for &(index, level) in &listed {
                VarInt(table.enchantments[index]).encode(&mut *out)?;
                VarInt(level.into()).encode(&mut *out)?;
            }
            (hidden & 1 == 0).encode(out)
        })?;
    }
    if nbt.get("Enchantments").is_some() {
        parts.add(Component::Glint, |out| true.encode(out))?;
    }
    if let Some(color) = display.and_then(|display| display.get("color").and_then(number)) {
        parts.add(Component::DyedColor, |out| {
            color.encode(&mut *out)?;
            if protocol < V1_21_5 {
                (hidden & 64 == 0).encode(out)?;
            }
            Ok(())
        })?;
    }
    potion(nbt, parts)?;
    if integer(nbt, "Unbreakable") != 0 {
        parts.add(Component::Unbreakable, |out| {
            if protocol < V1_21_5 {
                (hidden & 4 == 0).encode(out)?;
            }
            Ok(())
        })?;
    }
    if protocol < V1_21_5 {
        if hidden & 32 != 0 {
            parts.add(Component::HideAdditional, |_| Ok(()))?;
        }
        if hidden & 2 != 0 {
            parts.add(Component::AttributeModifiers, |out| {
                VarInt(0).encode(&mut *out)?;
                false.encode(out)
            })?;
        }
    } else if hidden != 0 {
        hide(hidden, parts)?;
    }
    profile(nbt, parts)
}

/// From 1.21.5 one component lists what a tooltip leaves out.
fn hide(hidden: i32, parts: &mut Components) -> Result<()> {
    let hidden_parts: Vec<_> = [
        (1, Component::Enchantments),
        (2, Component::AttributeModifiers),
        (4, Component::Unbreakable),
        (32, Component::PotionContents),
        (64, Component::DyedColor),
    ]
    .into_iter()
    .filter(|(flag, _)| hidden & flag != 0)
    .filter_map(|(_, component)| parts.id(component))
    .collect();
    let protocol = parts.table.protocol;
    parts.add(Component::TooltipDisplay, |out| {
        if protocol >= V26_4 {
            true.encode(&mut *out)?; // Split long lines.
        }
        false.encode(&mut *out)?; // Show the tooltip itself.
        VarInt(hidden_parts.len() as i32).encode(&mut *out)?;
        hidden_parts
            .iter()
            .try_for_each(|id| VarInt(*id).encode(&mut *out))
    })
}

fn potion(nbt: &Compound, parts: &mut Components) -> Result<()> {
    let potion = text_of(nbt, "Potion").map(strip);
    // 1.20.5 dropped the empty potion, so its numbers are one lower.
    let potion = potion
        .and_then(|name| POTIONS.iter().position(|known| *known == name))
        .filter(|index| *index > 0)
        .map(|index| index as i32 - 1);
    let color = nbt.get("CustomPotionColor").and_then(number);
    let effects = effects(nbt);
    if potion.is_none() && color.is_none() && effects.is_empty() {
        return Ok(());
    }
    let protocol = parts.table.protocol;
    parts.add(Component::PotionContents, |out| {
        potion.is_some().encode(&mut *out)?;
        if let Some(potion) = potion {
            VarInt(potion).encode(&mut *out)?;
        }
        color.is_some().encode(&mut *out)?;
        if let Some(color) = color {
            color.encode(&mut *out)?;
        }
        VarInt(effects.len() as i32).encode(&mut *out)?;
        for &(id, amplifier, duration) in &effects {
            VarInt(id - 1).encode(&mut *out)?;
            VarInt(amplifier.into()).encode(&mut *out)?;
            VarInt(duration).encode(&mut *out)?;
            false.encode(&mut *out)?; // Not from a beacon.
            true.encode(&mut *out)?; // Particles.
            true.encode(&mut *out)?; // Icon.
            false.encode(&mut *out)?; // No effect underneath.
        }
        if protocol >= V1_21_2 {
            false.encode(out)?; // No custom name.
        }
        Ok(())
    })
}

/// The skin of a player head.
fn profile(nbt: &Compound, parts: &mut Components) -> Result<()> {
    let (name, owner) = match nbt.get("SkullOwner") {
        // A name alone, for which the client looks up the skin.
        Some(Value::String(name)) => (Some(name.as_str()), None),
        Some(Value::Compound(owner)) => (None, Some(owner)),
        _ => return Ok(()),
    };
    let textures = match owner.and_then(|owner| owner.get("Properties")) {
        Some(Value::Compound(properties)) => compounds(properties, "textures"),
        _ => &[],
    };
    let id = owner.and_then(|owner| owner.get("Id")).and_then(uuid);
    let protocol = parts.table.protocol;
    parts.add(Component::Profile, |out| {
        if protocol >= V1_21_9 {
            false.encode(&mut *out)?; // Not a complete profile.
        }
        name.encode(&mut *out)?;
        id.is_some().encode(&mut *out)?;
        if let Some(id) = id {
            id.encode(&mut *out)?;
        }
        VarInt(textures.len() as i32).encode(&mut *out)?;
        for texture in textures {
            "textures".encode(&mut *out)?;
            text_of(texture, "Value").unwrap_or("").encode(&mut *out)?;
            let signature = text_of(texture, "Signature");
            signature.encode(&mut *out)?;
        }
        if protocol >= V1_21_9 {
            // No body, cape, elytra, or model of its own.
            [false; 4]
                .iter()
                .try_for_each(|none| none.encode(&mut *out))?;
        }
        Ok(())
    })
}

/// "fire_aspect" as "Fire Aspect".
fn title(name: &str) -> String {
    let words = name.split('_').map(|word| {
        let mut letters = word.chars();
        let first = letters.next().map(|letter| letter.to_ascii_uppercase());
        first.into_iter().chain(letters).collect::<String>()
    });
    words.collect::<Vec<_>>().join(" ")
}

fn roman(level: i16) -> String {
    const NUMERALS: [&str; 10] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"];
    let numeral = usize::try_from(level - 1).ok();
    numeral
        .and_then(|index| NUMERALS.get(index))
        .map_or_else(|| level.to_string(), |numeral| (*numeral).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something that a release lacks shares its number with what is shown in
    /// its place, so two of them alike would be a mix-up.
    #[test]
    fn everything_that_can_be_sold_is_known_on_every_release() {
        use crate::game::items::{placed_block, sellable};
        let sold: Vec<_> = ItemKind::ALL
            .into_iter()
            .filter(|item| sellable(*item))
            .collect();
        assert!(sold.len() > 100, "only {}", sold.len());
        for table in Table::all().iter().chain([&OLDEST]) {
            let mut items = std::collections::HashMap::new();
            let mut blocks = std::collections::HashMap::new();
            for &item in &sold {
                let protocol = table.protocol;
                if let Some(other) = items.insert(table.item(item), item) {
                    panic!("{protocol}: {item:?} is the same as {other:?}");
                }
                let Some(block) = placed_block(item) else {
                    continue;
                };
                if let Some(other) = blocks.insert(table.state(block), item) {
                    panic!("{protocol}: {item:?} places the same as {other:?}");
                }
            }
        }
    }

    #[test]
    fn potions_are_damage_values_on_1_8() {
        let mut nbt = Compound::new();
        nbt.insert("Potion", "minecraft:strong_swiftness");
        let drink = ItemStack::new(ItemKind::Potion, 1, Some(nbt.clone()));
        let splash = ItemStack::new(ItemKind::SplashPotion, 1, Some(nbt));
        assert_eq!(damage(&OLDEST, &drink, 0), 8226);
        assert_eq!(damage(&OLDEST, &splash, 0), 16418);
    }

    #[test]
    fn beds_have_a_color_only_since_1_12() {
        let bed = ItemStack::new(ItemKind::RedBed, 1, None);
        for (protocol, color) in [(V1_8, 0), (V1_9, 0), (V1_11, 0), (V1_12, 14), (V1_12_2, 14)] {
            let table = Table::find(protocol).unwrap_or(&OLDEST);
            let mut out = Vec::new();
            stack(table, &bed, &mut out).unwrap();
            // The number 355, one of them, then the color.
            assert_eq!(out, [1, 99, 1, 0, color, 0], "{protocol}");
        }
    }
}
