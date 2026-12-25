use anyhow::{ensure, Result};
use valence::protocol::{Decode, VarInt};

pub(super) struct Palette {
    pub(super) bits: u8,
    pub(super) values: Vec<u64>,
    pub(super) words: Vec<u64>,
}

impl Palette {
    pub(super) fn read(body: &mut &[u8], max_indirect: u8, entries: usize) -> Result<Self> {
        let bits = u8::decode(body)?;
        ensure!(bits <= 32, "invalid chunk palette bit width");
        let values = if bits == 0 {
            vec![VarInt::decode(body)?.0 as u64]
        } else if bits <= max_indirect {
            let size = VarInt::decode(body)?.0;
            ensure!(
                (1..=(1 << bits)).contains(&size),
                "invalid chunk palette size"
            );
            (0..size)
                .map(|_| Ok(VarInt::decode(body)?.0 as u64))
                .collect::<Result<_>>()?
        } else {
            Vec::new()
        };
        let word_count = VarInt::decode(body)?.0;
        let expected = if bits == 0 {
            0
        } else {
            entries.div_ceil(64 / usize::from(bits))
        };
        ensure!(
            usize::try_from(word_count).ok() == Some(expected),
            "invalid chunk palette length"
        );
        let words = (0..expected)
            .map(|_| u64::decode(body))
            .collect::<Result<_>>()?;
        Ok(Self {
            bits,
            values,
            words,
        })
    }

    /// The stored number: a palette index, or the value itself without a palette.
    pub(super) fn raw(&self, index: usize) -> u64 {
        let per_word = 64 / usize::from(self.bits);
        let offset = index % per_word * usize::from(self.bits);
        (self.words[index / per_word] >> offset) & ((1 << self.bits) - 1)
    }

    pub(super) fn at(&self, index: usize) -> Result<u64> {
        if self.bits == 0 {
            return Ok(self.values[0]);
        }
        let raw = self.raw(index);
        if self.values.is_empty() {
            Ok(raw)
        } else {
            self.values
                .get(raw as usize)
                .copied()
                .ok_or_else(|| anyhow::anyhow!("invalid palette index"))
        }
    }
}

/// The enchantments of 1.20.1 in the order of their IDs.
pub(super) const ENCHANTMENTS: [&str; 39] = [
    "protection",
    "fire_protection",
    "feather_falling",
    "blast_protection",
    "projectile_protection",
    "respiration",
    "aqua_affinity",
    "thorns",
    "depth_strider",
    "frost_walker",
    "binding_curse",
    "soul_speed",
    "swift_sneak",
    "sharpness",
    "smite",
    "bane_of_arthropods",
    "knockback",
    "fire_aspect",
    "looting",
    "sweeping",
    "efficiency",
    "silk_touch",
    "unbreaking",
    "fortune",
    "power",
    "punch",
    "flame",
    "infinity",
    "luck_of_the_sea",
    "lure",
    "loyalty",
    "impaling",
    "riptide",
    "channeling",
    "multishot",
    "quick_charge",
    "piercing",
    "mending",
    "vanishing_curse",
];

/// The potions of 1.20.1 in the order of their IDs.
pub(super) const POTIONS: [&str; 43] = [
    "empty",
    "water",
    "mundane",
    "thick",
    "awkward",
    "night_vision",
    "long_night_vision",
    "invisibility",
    "long_invisibility",
    "leaping",
    "long_leaping",
    "strong_leaping",
    "fire_resistance",
    "long_fire_resistance",
    "swiftness",
    "long_swiftness",
    "strong_swiftness",
    "slowness",
    "long_slowness",
    "strong_slowness",
    "turtle_master",
    "long_turtle_master",
    "strong_turtle_master",
    "water_breathing",
    "long_water_breathing",
    "healing",
    "strong_healing",
    "harming",
    "strong_harming",
    "poison",
    "long_poison",
    "strong_poison",
    "regeneration",
    "long_regeneration",
    "strong_regeneration",
    "strength",
    "long_strength",
    "strong_strength",
    "weakness",
    "long_weakness",
    "luck",
    "slow_falling",
    "long_slow_falling",
];
