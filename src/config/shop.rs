//! The shop, `shop.toml`: what is sold, for how much, and what upgrades and
//! traps do. The file is the only list; a match keeps the shop it began with.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use valence::prelude::{bevy_ecs, ItemKind, Resource};
use valence::protocol::status_effects::StatusEffect;

use super::{Mistakes, Prices};
use crate::game::items::{self, Armor};
use crate::maps::valid_id;

/// The default shop, with comments.
pub const SHOP_FILE: &str = include_str!("shop.toml");

/// Places in a menu.
pub const PAGE: usize = 21;
const CATEGORIES: usize = 7;
const ROW: usize = 7;
/// The traps that a team can have queued.
pub const QUEUE: usize = 3;
/// Longest name and description, in letters.
const NAME: usize = 48;
const TEXT: usize = 200;

/// The shop for matches that are made from now on.
#[derive(Resource, Clone, Debug)]
pub struct Store(pub Arc<Shop>);

impl Default for Store {
    fn default() -> Self {
        Self(Arc::new(Shop::default()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Currency {
    Iron,
    Gold,
    Diamond,
    Emerald,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Price {
    pub currency: Currency,
    pub amount: i8,
}

/// A price, and the one for bigger teams where it differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    pub price: Price,
    pub team: Option<Price>,
}

impl Cost {
    /// What it is in a mode with this price list.
    pub fn at(&self, prices: Prices) -> Price {
        self.team
            .filter(|_| prices == Prices::TeamPrice)
            .unwrap_or(self.price)
    }
}

/// What a product gives.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goods {
    /// Items, which stack with any like them.
    Items(#[serde(with = "by_name")] ItemKind, i8),
    /// In the team's color.
    Wool(i8),
    Glass(i8),
    /// A special item, told apart by its tag.
    Tagged(#[serde(with = "by_name")] ItemKind, i8, String),
    Potion {
        count: i8,
        #[serde(with = "by_name")]
        effect: StatusEffect,
        level: u8,
        seconds: i32,
        color: i32,
    },
    Armor(Armor),
    Shears,
    /// The next tier of each.
    Pickaxe,
    Axe,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
    #[serde(with = "by_name")]
    pub icon: ItemKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Product {
    pub id: String,
    pub name: String,
    pub text: String,
    /// Its place in `Shop::categories`.
    pub category: usize,
    pub goods: Goods,
    pub enchantments: Vec<(String, i16)>,
    /// The item itself carries the name.
    pub own_name: bool,
    /// One, or one for each tier of a tool.
    pub costs: Vec<Cost>,
}

/// What an upgrade does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Perk {
    Sharpness,
    Protection,
    Haste,
    Forge,
    HealPool,
    DragonBuff,
}

impl Perk {
    /// The most levels that make a difference.
    fn levels(self) -> usize {
        match self {
            Self::Protection | Self::Forge => 4,
            Self::Haste => 5,
            _ => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    pub text: String,
    pub cost: Cost,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Upgrade {
    pub id: String,
    pub name: String,
    #[serde(with = "by_name")]
    pub icon: ItemKind,
    pub text: String,
    pub does: Perk,
    pub levels: Vec<Level>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trap {
    pub id: String,
    pub name: String,
    #[serde(with = "by_name")]
    pub icon: ItemKind,
    pub text: String,
    /// The effects are for the team near its base, not for the intruder.
    pub for_team: bool,
    /// Effects, levels and ticks.
    #[serde(with = "by_name::list")]
    pub effects: Vec<(StatusEffect, u8, i64)>,
    /// Ends the invisibility of the intruder.
    pub reveals: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shop {
    pub categories: Vec<Category>,
    pub items: Vec<Product>,
    /// The first Quick Buy page, as places in `items`.
    pub quick_buy: Vec<Option<usize>>,
    pub upgrades: Vec<Upgrade>,
    pub traps: Vec<Trap>,
    /// By how many traps are queued already.
    pub trap_costs: Vec<Cost>,
}

impl Default for Shop {
    fn default() -> Self {
        let file = toml::from_str(SHOP_FILE).expect("the default shop can be read");
        Self::build(file, &mut Vec::new(), &mut Vec::new())
    }
}

impl Shop {
    pub fn find(&self, id: &str) -> Option<usize> {
        self.items.iter().position(|product| product.id == id)
    }
}

/// `shop.toml` as it is written.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShopFile {
    quick_buy: Option<Vec<String>>,
    trap_prices: Option<Vec<toml::Value>>,
    category: Option<Vec<RawCategory>>,
    item: Option<Vec<RawItem>>,
    upgrade: Option<Vec<RawUpgrade>>,
    trap: Option<Vec<RawTrap>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCategory {
    id: String,
    name: String,
    icon: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawItem {
    id: String,
    category: String,
    name: String,
    #[serde(default)]
    text: String,
    gives: String,
    amount: Option<i64>,
    #[serde(default)]
    own_name: bool,
    #[serde(default)]
    enchantments: BTreeMap<String, i64>,
    potion: Option<RawPotion>,
    price: toml::Value,
    team_price: Option<toml::Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPotion {
    effect: String,
    #[serde(default = "one")]
    level: i64,
    seconds: i64,
    color: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawUpgrade {
    id: String,
    name: String,
    icon: String,
    #[serde(default)]
    text: String,
    does: Perk,
    levels: Vec<RawLevel>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLevel {
    #[serde(default)]
    text: String,
    price: toml::Value,
    team_price: Option<toml::Value>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Side {
    Intruder,
    Team,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTrap {
    id: String,
    name: String,
    icon: String,
    #[serde(default)]
    text: String,
    on: Side,
    #[serde(default)]
    effects: Vec<RawEffect>,
    #[serde(default)]
    reveals: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEffect {
    effect: String,
    #[serde(default = "one")]
    level: i64,
    seconds: i64,
}

fn one() -> i64 {
    1
}

/// The effects that do something in Rustbed, and the colors of their drinks.
const EFFECTS: [(&str, StatusEffect, i32); 12] = [
    ("speed", StatusEffect::Speed, 0x7CAFC6),
    ("slowness", StatusEffect::Slowness, 0x5A6C81),
    ("haste", StatusEffect::Haste, 0xD9C043),
    ("mining_fatigue", StatusEffect::MiningFatigue, 0x4A4217),
    ("strength", StatusEffect::Strength, 0x932423),
    ("jump_boost", StatusEffect::JumpBoost, 0x22FF4C),
    ("regeneration", StatusEffect::Regeneration, 0xCD5CAB),
    ("resistance", StatusEffect::Resistance, 0x99453A),
    ("invisibility", StatusEffect::Invisibility, 0x7F8392),
    ("blindness", StatusEffect::Blindness, 0x1F1F23),
    ("poison", StatusEffect::Poison, 0x4E9331),
    ("absorption", StatusEffect::Absorption, 0x2552A5),
];

/// Items and effects by their names, for the feed of the bots.
mod by_name {
    use std::borrow::Cow;

    use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};
    use valence::prelude::ItemKind;
    use valence::protocol::status_effects::StatusEffect;

    pub trait Named: Copy {
        fn name(self) -> &'static str;
        fn find(name: &str) -> Option<Self>;
    }

    impl Named for ItemKind {
        fn name(self) -> &'static str {
            self.to_str()
        }

        fn find(name: &str) -> Option<Self> {
            Self::from_str(name)
        }
    }

    impl Named for StatusEffect {
        fn name(self) -> &'static str {
            let found = super::EFFECTS.iter().find(|(_, effect, _)| *effect == self);
            found.map_or("", |(name, ..)| name)
        }

        fn find(name: &str) -> Option<Self> {
            let found = super::EFFECTS.iter().find(|(known, ..)| *known == name);
            found.map(|(_, effect, _)| *effect)
        }
    }

    pub fn serialize<T: Named, S: Serializer>(one: &T, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(Named::name(*one))
    }

    pub fn deserialize<'de, T: Named, D: Deserializer<'de>>(from: D) -> Result<T, D::Error> {
        let name = Cow::<str>::deserialize(from)?;
        T::find(&name).ok_or_else(|| D::Error::custom(format!("{name:?} is not known")))
    }

    /// Effects with their levels and ticks.
    pub mod list {
        use super::*;

        type Effects = Vec<(StatusEffect, u8, i64)>;

        pub fn serialize<S: Serializer>(all: &Effects, serializer: S) -> Result<S::Ok, S::Error> {
            // `StatusEffect` has a `name` of its own, which is another one.
            let all = all
                .iter()
                .map(|(one, level, ticks)| (Named::name(*one), *level, *ticks));
            all.collect::<Vec<_>>().serialize(serializer)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Effects, D::Error> {
            let all = Vec::<(String, u8, i64)>::deserialize(from)?;
            let known = all.into_iter().map(|(name, level, ticks)| {
                let effect = StatusEffect::find(&name);
                let effect = effect.ok_or_else(|| D::Error::custom(format!("{name:?}")))?;
                Ok((effect, level, ticks))
            });
            known.collect()
        }
    }
}

/// The enchantments that do something on a sold item.
const ENCHANTMENTS: [&str; 5] = ["knockback", "sharpness", "efficiency", "power", "punch"];

/// Special goods by the name that `gives` has for them: the item, its tag, and
/// whether it always carries its name.
fn special(name: &str, count: i8) -> Option<(Goods, bool)> {
    let item = |kind| Goods::Items(kind, count);
    Some(match name {
        "wool" => (Goods::Wool(count), false),
        "glass" => (Goods::Glass(count), false),
        "chain_armor" => (Goods::Armor(Armor::Chain), false),
        "iron_armor" => (Goods::Armor(Armor::Iron), false),
        "diamond_armor" => (Goods::Armor(Armor::Diamond), false),
        "shears" => (Goods::Shears, false),
        "pickaxe" => (Goods::Pickaxe, false),
        "axe" => (Goods::Axe, false),
        "fireball" => (item(ItemKind::FireCharge), false),
        "bed_bug" => (item(ItemKind::Snowball), true),
        "dream_defender" => (item(ItemKind::IronGolemSpawnEgg), true),
        "bridge_egg" => (item(ItemKind::Egg), true),
        "magic_milk" => (item(ItemKind::MilkBucket), true),
        "popup_tower" => (Goods::Tagged(ItemKind::Chest, count, "tower".into()), true),
        "player_tracker" => (
            Goods::Tagged(ItemKind::Compass, count, "compass".into()),
            true,
        ),
        _ => return None,
    })
}

/// Reads a price such as "4 iron".
fn parse_price(text: &str) -> Option<Price> {
    let mut words = text.split_whitespace();
    let amount = words.next()?.parse().ok().filter(|amount| *amount > 0)?;
    let currency = match words.next()?.to_ascii_lowercase().as_str() {
        "iron" => Currency::Iron,
        "gold" => Currency::Gold,
        "diamond" | "diamonds" => Currency::Diamond,
        "emerald" | "emeralds" => Currency::Emerald,
        _ => return None,
    };
    words.next().is_none().then_some(Price { currency, amount })
}

/// Collects mistakes while a file becomes a shop.
struct Builder<'a> {
    errors: &'a mut Mistakes,
    ids: Vec<String>,
}

impl Builder<'_> {
    fn error(&mut self, key: impl Into<String>, message: impl Into<String>) {
        self.errors.push((key.into(), message.into()));
    }

    fn id(&mut self, key: &str, id: &str) {
        if !valid_id(id) {
            let message = "must be small letters, digits, _ or -, at most 32 of them.";
            self.error(format!("{key}.id"), message);
        } else if self.ids.iter().any(|known| known == id) {
            self.error(format!("{key}.id"), "is there twice. Give one another id.");
        }
        self.ids.push(id.to_owned());
    }

    fn texts(&mut self, key: &str, name: &str, text: &str) {
        let bad = |text: &str| text.chars().any(|c| c.is_control() || c == '§');
        if name.trim().is_empty() || name.chars().count() > NAME || bad(name) {
            let message = format!("must have 1 to {NAME} plain letters.");
            self.error(format!("{key}.name"), message);
        }
        if text.chars().count() > TEXT || bad(text) {
            let message = format!("must have at most {TEXT} plain letters.");
            self.error(format!("{key}.text"), message);
        }
    }

    fn icon(&mut self, key: &str, name: &str) -> ItemKind {
        let kind = ItemKind::from_str(name.strip_prefix("minecraft:").unwrap_or(name));
        kind.filter(|kind| *kind != ItemKind::Air)
            .unwrap_or_else(|| {
                let message = format!("is no item: \"{name}\".");
                self.error(format!("{key}.icon"), message);
                ItemKind::Stone
            })
    }

    fn number(&mut self, key: String, value: i64, low: i64, high: i64) -> i64 {
        if !(low..=high).contains(&value) {
            self.error(key, format!("must be from {low} to {high}, not {value}."));
        }
        value.clamp(low, high)
    }

    fn count<T>(&mut self, key: &str, list: &[T], most: usize) {
        if list.len() > most {
            let message = format!("is listed {} times. At most {most} fit.", list.len());
            self.error(format!("{key}.{most}"), message);
        }
    }

    fn price(&mut self, key: &str, value: &toml::Value) -> Price {
        let price = value.as_str().and_then(parse_price);
        price.unwrap_or_else(|| {
            let message = "must be a price from 1 to 127, such as \"4 iron\", \"4 gold\", \
                           \"4 diamonds\" or \"4 emeralds\".";
            self.error(key, message);
            Price {
                currency: Currency::Iron,
                amount: 1,
            }
        })
    }

    /// "4 iron", or `{ price = "4 iron", team_price = "8 iron" }`.
    fn cost(&mut self, key: &str, value: &toml::Value, team: Option<&toml::Value>) -> Cost {
        if let (Some(table), None) = (value.as_table(), team) {
            let known = |key: &String| key == "price" || key == "team_price";
            if let (Some(price), true) = (table.get("price"), table.keys().all(known)) {
                let team = table.get("team_price");
                return Cost {
                    price: self.price(&format!("{key}.price"), price),
                    team: team.map(|team| self.price(&format!("{key}.team_price"), team)),
                };
            }
        }
        let team_key = match key.strip_suffix("price") {
            Some(start) => format!("{start}team_price"),
            None => key.to_owned(),
        };
        Cost {
            price: self.price(key, value),
            team: team.map(|team| self.price(&team_key, team)),
        }
    }

    fn effect(
        &mut self,
        key: &str,
        name: &str,
        level: i64,
        seconds: i64,
    ) -> (StatusEffect, u8, i64, i32) {
        let known = EFFECTS.iter().find(|(known, ..)| *known == name);
        let &(_, effect, color) = known.unwrap_or_else(|| {
            let names = EFFECTS.map(|(name, ..)| name).join(", ");
            self.error(format!("{key}.effect"), format!("must be one of {names}."));
            &EFFECTS[0]
        });
        let level = self.number(format!("{key}.level"), level, 1, 10);
        let seconds = self.number(format!("{key}.seconds"), seconds, 1, 3600);
        (effect, level as u8, seconds, color)
    }

    fn item(&mut self, key: &str, raw: RawItem, categories: &[Category]) -> Product {
        self.id(key, &raw.id);
        self.texts(key, &raw.name, &raw.text);
        let category = categories.iter().position(|c| c.id == raw.category);
        if category.is_none() {
            let message = format!("is \"{}\", which is no category here.", raw.category);
            self.error(format!("{key}.category"), message);
        }
        let amount = raw.amount.unwrap_or(1);
        let count = self.number(format!("{key}.amount"), amount, 1, 64) as i8;
        let name = raw.gives.strip_prefix("minecraft:").unwrap_or(&raw.gives);
        let (goods, named) = if name == "potion" {
            (self.potion(key, raw.potion.as_ref(), count), true)
        } else {
            if raw.potion.is_some() {
                let message = "is only for gives = \"potion\".";
                self.error(format!("{key}.potion"), message);
            }
            let plain = || {
                let kind = ItemKind::from_str(name)?;
                items::sellable(kind).then_some((Goods::Items(kind, count), false))
            };
            special(name, count).or_else(plain).unwrap_or_else(|| {
                let message = format!(
                    "is \"{name}\", which cannot be sold. docs/customize.md lists what can."
                );
                self.error(format!("{key}.gives"), message);
                (Goods::Wool(1), false)
            })
        };
        let single = matches!(
            goods,
            Goods::Armor(_) | Goods::Shears | Goods::Pickaxe | Goods::Axe
        );
        if single && amount != 1 {
            self.error(format!("{key}.amount"), "must be left out for gear.");
        }
        if single && (raw.own_name || !raw.enchantments.is_empty()) {
            let message = "is gear, which has its own name and enchantments.";
            self.error(format!("{key}.gives"), message);
        }
        for (enchantment, &level) in &raw.enchantments {
            let key = format!("{key}.enchantments.{enchantment}");
            if ENCHANTMENTS.contains(&enchantment.as_str()) {
                self.number(key, level, 1, 10);
            } else {
                let message = format!("does nothing. Use {}.", ENCHANTMENTS.join(", "));
                self.error(key, message);
            }
        }
        Product {
            costs: self.item_costs(key, &goods, &raw),
            id: raw.id,
            name: raw.name,
            text: raw.text,
            category: category.unwrap_or(0),
            goods,
            enchantments: raw
                .enchantments
                .into_iter()
                .map(|(name, level)| (name, level.clamp(1, 10) as i16))
                .collect(),
            own_name: named || raw.own_name,
        }
    }

    fn potion(&mut self, key: &str, raw: Option<&RawPotion>, count: i8) -> Goods {
        let key = format!("{key}.potion");
        let Some(raw) = raw else {
            let message =
                "is missing. Add such as { effect = \"speed\", level = 2, seconds = 45 }.";
            self.error(key, message);
            return Goods::Wool(1);
        };
        let (effect, level, seconds, usual) =
            self.effect(&key, &raw.effect, raw.level, raw.seconds);
        let color = match &raw.color {
            None => usual,
            Some(text) => {
                let digits = text.strip_prefix('#').filter(|digits| {
                    digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit())
                });
                let color = digits.and_then(|digits| i32::from_str_radix(digits, 16).ok());
                color.unwrap_or_else(|| {
                    let message = "must be a color such as \"#7CAFC6\".";
                    self.error(format!("{key}.color"), message);
                    usual
                })
            }
        };
        Goods::Potion {
            count,
            effect,
            level,
            seconds: seconds as i32,
            color,
        }
    }

    fn item_costs(&mut self, key: &str, goods: &Goods, raw: &RawItem) -> Vec<Cost> {
        let key = format!("{key}.price");
        let tiers = match goods {
            Goods::Pickaxe | Goods::Axe => items::PICKAXES.len(),
            _ => 1,
        };
        if tiers == 1 {
            return vec![self.cost(&key, &raw.price, raw.team_price.as_ref())];
        }
        let list = raw.price.as_array().filter(|list| list.len() == tiers);
        let Some(list) = list.filter(|_| raw.team_price.is_none()) else {
            let message = format!(
                "must be a list of {tiers}, one for each tier. A tier with a team price is \
                 {{ price = \"4 iron\", team_price = \"8 iron\" }}."
            );
            self.error(key, message);
            return Vec::new();
        };
        let costs = list.iter().enumerate();
        costs
            .map(|(tier, value)| self.cost(&format!("{key}.{tier}"), value, None))
            .collect()
    }

    fn upgrade(&mut self, key: &str, raw: RawUpgrade) -> Upgrade {
        self.id(key, &raw.id);
        self.texts(key, &raw.name, &raw.text);
        let most = raw.does.levels();
        if raw.levels.is_empty() || raw.levels.len() > most {
            let message = format!("must have 1 to {most} for this upgrade.");
            self.error(format!("{key}.levels"), message);
        }
        let icon = self.icon(key, &raw.icon);
        let levels = raw.levels.into_iter().enumerate().map(|(number, level)| {
            let key = format!("{key}.levels.{number}");
            self.texts(&key, "level", &level.text);
            let team = level.team_price.as_ref();
            Level {
                cost: self.cost(&format!("{key}.price"), &level.price, team),
                text: level.text,
            }
        });
        Upgrade {
            levels: levels.collect(),
            id: raw.id,
            name: raw.name,
            icon,
            text: raw.text,
            does: raw.does,
        }
    }

    fn trap(&mut self, key: &str, raw: RawTrap) -> Trap {
        self.id(key, &raw.id);
        self.texts(key, &raw.name, &raw.text);
        let icon = self.icon(key, &raw.icon);
        let effects = raw.effects.iter().enumerate().map(|(number, effect)| {
            let key = format!("{key}.effects.{number}");
            let (effect, level, seconds, _) =
                self.effect(&key, &effect.effect, effect.level, effect.seconds);
            (effect, level, seconds * 20)
        });
        Trap {
            effects: effects.collect(),
            id: raw.id,
            name: raw.name,
            icon,
            text: raw.text,
            for_team: matches!(raw.on, Side::Team),
            reveals: raw.reveals,
        }
    }
}

impl Shop {
    /// The shop of a file. What the file leaves out whole is as in the default
    /// one. With errors the result is not to be used.
    pub fn build(file: ShopFile, errors: &mut Mistakes, warnings: &mut Mistakes) -> Self {
        let mut usual: ShopFile = toml::from_str(SHOP_FILE).expect("the default shop can be read");
        let ids = Vec::new();
        let mut builder = Builder { errors, ids };
        let numbered = |kind: &str, index: usize| format!("{kind}.{index}");

        let categories = file.category.or(usual.category.take()).unwrap_or_default();
        builder.count("category", &categories, CATEGORIES);
        let categories: Vec<_> = categories
            .into_iter()
            .enumerate()
            .map(|(index, raw)| {
                let key = numbered("category", index);
                builder.id(&key, &raw.id);
                builder.texts(&key, &raw.name, "");
                Category {
                    icon: builder.icon(&key, &raw.icon),
                    id: raw.id,
                    name: raw.name,
                }
            })
            .collect();
        // A category may share its name with an item.
        builder.ids.clear();

        let items = file.item.or(usual.item.take()).unwrap_or_default();
        let items: Vec<_> = items
            .into_iter()
            .enumerate()
            .map(|(index, raw)| builder.item(&numbered("item", index), raw, &categories))
            .collect();
        for (number, category) in categories.iter().enumerate() {
            let mut listed = items.iter().enumerate();
            let over = listed
                .by_ref()
                .filter(|(_, item)| item.category == number)
                .nth(PAGE);
            if let Some((index, _)) = over {
                let message = format!("is full: {} has room for {PAGE} items.", category.id);
                builder.error(format!("item.{index}.category"), message);
            }
        }

        let upgrades = file.upgrade.or(usual.upgrade.take()).unwrap_or_default();
        builder.count("upgrade", &upgrades, ROW);
        let upgrades: Vec<_> = upgrades
            .into_iter()
            .enumerate()
            .map(|(index, raw)| builder.upgrade(&numbered("upgrade", index), raw))
            .collect();
        for (index, upgrade) in upgrades.iter().enumerate() {
            if upgrades[..index].iter().any(|u| u.does == upgrade.does) {
                let message = "is what another upgrade does already.";
                builder.error(format!("upgrade.{index}.does"), message);
            }
        }

        let traps = file.trap.or(usual.trap.take()).unwrap_or_default();
        builder.count("trap", &traps, ROW);
        let traps = traps
            .into_iter()
            .enumerate()
            .map(|(index, raw)| builder.trap(&numbered("trap", index), raw))
            .collect();
        let prices = file.trap_prices.or(usual.trap_prices.take());
        let prices = prices.unwrap_or_default();
        if prices.is_empty() || prices.len() > QUEUE {
            let message = format!("must have 1 to {QUEUE} prices.");
            builder.error("trap_prices", message);
        }
        let trap_costs = prices
            .iter()
            .enumerate()
            .map(|(index, value)| builder.cost(&numbered("trap_prices", index), value, None))
            .collect();

        let quick = file.quick_buy.or(usual.quick_buy.take());
        let quick = quick.unwrap_or_default();
        if quick.len() > PAGE {
            builder.error("quick_buy", format!("has room for {PAGE} items."));
        }
        let mut quick_buy: Vec<_> = quick
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let found = items.iter().position(|item| item.id == *id);
                if found.is_none() && !id.is_empty() {
                    let message = format!("is \"{id}\", which is not sold. The place stays empty.");
                    warnings.push((numbered("quick_buy", index), message));
                }
                found
            })
            .collect();
        quick_buy.resize(PAGE, None);
        Self {
            categories,
            items,
            quick_buy,
            upgrades,
            traps,
            trap_costs,
        }
    }
}

/// A price as `gameplay.toml` had it before there was a `shop.toml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OldPrice {
    currency: Currency,
    amount: i8,
    #[serde(default)]
    team_amount: Option<i8>,
}

impl OldPrice {
    fn words(self, amount: i8) -> String {
        let name = match self.currency {
            Currency::Iron => "iron",
            Currency::Gold => "gold",
            Currency::Diamond if amount == 1 => "diamond",
            Currency::Diamond => "diamonds",
            Currency::Emerald if amount == 1 => "emerald",
            Currency::Emerald => "emeralds",
        };
        format!("{amount} {name}")
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct OldPrices {
    prices: BTreeMap<String, OldPrice>,
    upgrades: BTreeMap<String, OldPrice>,
}

/// The default `shop.toml` with the prices that a host changed in an older
/// `gameplay.toml`, and how many there were. `None` if that cannot be read.
pub fn carry_over(gameplay: &str) -> Option<(String, usize)> {
    let old: OldPrices = toml::from_str(gameplay).ok()?;
    let usual = Shop::default();
    let mut file: toml_edit::DocumentMut = SHOP_FILE.parse().expect("the default shop");
    let mut changed = 0;
    for (id, price) in old.prices.iter().chain(&old.upgrades) {
        let Some((path, now)) = place_of(&usual, id) else {
            continue; // It did nothing before either.
        };
        let valid = |amount: i8| amount > 0;
        let new = |amount| Price {
            currency: price.currency,
            amount,
        };
        let cost = Cost {
            price: new(price.amount),
            team: price.team_amount.map(new),
        };
        if cost == now || !valid(price.amount) || !price.team_amount.is_none_or(valid) {
            continue;
        }
        changed += 1;
        write_price(&mut file, path, *price);
    }
    Some((file.to_string(), changed))
}

/// Where the price with an old name is now.
enum Place {
    Item(usize),
    Tier(usize, usize),
    Level(usize, usize),
    Trap(usize),
}

fn place_of(shop: &Shop, old: &str) -> Option<(Place, Cost)> {
    if let Some(number) = old.strip_prefix("trap_") {
        let index = number.parse::<usize>().ok()?.checked_sub(1)?;
        return Some((Place::Trap(index), *shop.trap_costs.get(index)?));
    }
    for (index, upgrade) in shop.upgrades.iter().enumerate() {
        let level = if upgrade.id == old {
            0
        } else {
            let number = old
                .strip_prefix(&upgrade.id)
                .and_then(|n| n.strip_prefix('_'));
            match number.and_then(|number| number.parse::<usize>().ok()) {
                Some(number) if number > 0 => number - 1,
                _ => continue,
            }
        };
        let cost = upgrade.levels.get(level)?.cost;
        return Some((Place::Level(index, level), cost));
    }
    let tiers = [
        "pickaxe",
        "iron_pickaxe",
        "golden_pickaxe",
        "diamond_pickaxe",
    ]
    .iter()
    .zip(["axe", "stone_axe", "iron_axe", "diamond_axe"]);
    for (tier, (pickaxe, axe)) in tiers.enumerate() {
        for (tool, name) in [("pickaxe", *pickaxe), ("axe", axe)] {
            if name == old {
                let index = shop.find(tool)?;
                let cost = *shop.items[index].costs.get(tier)?;
                return Some((Place::Tier(index, tier), cost));
            }
        }
    }
    let index = shop.find(old)?;
    Some((Place::Item(index), shop.items[index].costs[0]))
}

fn write_price(file: &mut toml_edit::DocumentMut, place: Place, price: OldPrice) {
    use toml_edit::{value, InlineTable, Value};
    let one = price.words(price.amount);
    let team = price.team_amount.map(|amount| price.words(amount));
    let entry = || match &team {
        None => Value::from(one.clone()),
        Some(team) => {
            let mut table = InlineTable::new();
            table.insert("price", one.clone().into());
            table.insert("team_price", team.clone().into());
            table.into()
        }
    };
    let list = |item: &mut toml_edit::Item, index: usize| {
        if let Some(list) = item.as_array_mut() {
            list.replace(index, entry());
        }
    };
    match place {
        Place::Trap(index) => list(&mut file["trap_prices"], index),
        Place::Tier(item, tier) => list(&mut file["item"][item]["price"], tier),
        Place::Item(item) => {
            let table = &mut file["item"][item];
            table["price"] = value(one);
            match (&team, table.as_table_mut()) {
                (Some(team), _) => table["team_price"] = value(team),
                (None, Some(table)) => {
                    table.remove("team_price");
                }
                _ => {}
            }
        }
        Place::Level(upgrade, level) => {
            let levels = file["upgrade"][upgrade]["levels"].as_array_mut();
            let level = levels.and_then(|levels| levels.get_mut(level)?.as_inline_table_mut());
            if let Some(level) = level {
                level.insert("price", one.into());
                match team {
                    Some(team) => _ = level.insert("team_price", team.into()),
                    None => _ = level.remove("team_price"),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
