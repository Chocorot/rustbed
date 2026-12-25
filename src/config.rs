//! Everything a host can change. The code reads these resources instead of
//! constants. `server::config_file` reads and checks the files.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use valence::prelude::{bevy_ecs, Resource};

/// Server settings, `config.toml`.
#[derive(Resource, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub address: String,
    pub motd: String,
    pub max_players: usize,
    pub countdown_seconds: u32,
    /// Names of the maps in use. None of them means all.
    pub maps: Vec<String>,
    /// Names of the players who may run admin commands.
    pub admins: Vec<String>,
    /// Players needed to start a match, by the mode's queue command. A mode
    /// that is not listed waits for a full roster.
    pub minimum_players: BTreeMap<String, usize>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            address: "127.0.0.1:25565".into(),
            motd: "Rustbed | Island Bed Wars".into(),
            max_players: crate::game::MAX_PLAYERS,
            countdown_seconds: 10,
            maps: Vec::new(),
            admins: Vec::new(),
            minimum_players: BTreeMap::new(),
        }
    }
}

/// `Settings::default()` as a file with comments. A test keeps them equal.
pub const SETTINGS_FILE: &str = r#"# Rustbed server settings. A line left out takes its default.
# The `reload` command reads this again. Only `address` needs a restart.

# Address and port to listen on. 127.0.0.1 lets only this computer in, without
# account checks. Use 0.0.0.0:25565 to let others in; accounts are then checked.
address = "127.0.0.1:25565"
# The line under the server name in the server list.
motd = "Rustbed | Island Bed Wars"
# Most players at once, from 1 to 1000.
max_players = 128
# Seconds between enough players and the start of a match.
countdown_seconds = 10
# Maps in use, by name. Empty means every map.
maps = []
# Names of the players who may run admin commands.
admins = []

# Players needed to start a match, at least 2. A mode left out waits for a full
# roster.
[minimum_players]
# bedwars_eight_one = 8
# bedwars_eight_two = 16
# bedwars_four_three = 12
# bedwars_four_four = 16
# bedwars_two_four = 8
"#;

/// The rules of a match, `gameplay.toml`. Times are in ticks, 20 to a second,
/// and speeds in blocks per second.
#[derive(Resource, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Gameplay {
    pub combat: Combat,
    pub healing: Healing,
    pub speeds: Speeds,
    pub projectiles: Projectiles,
    pub generators: Generators,
    pub rounds: Rounds,
    pub prices: Prices,
    pub upgrades: UpgradeCosts,
    pub timeline: Timeline,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Combat {
    pub health: f32,
    pub fist_damage: f32,
    pub wooden_sword_damage: f32,
    pub stone_sword_damage: f32,
    pub iron_sword_damage: f32,
    pub sharpness_bonus: f32,
    pub critical_multiplier: f32,
    pub hurt_ticks: i64,
    pub attack_reach: f64,
    pub block_reach: f64,
    pub knockback: f32,
    pub sprint_knockback: f32,
    pub knockback_up: f32,
    pub safe_fall_blocks: f64,
    pub spawn_protection_ticks: i64,
    /// How long after a hit a fall into the void still counts for the attacker.
    pub kill_credit_ticks: i64,
}

impl Default for Combat {
    fn default() -> Self {
        Self {
            health: 20.0,
            fist_damage: 1.0,
            wooden_sword_damage: 5.0,
            stone_sword_damage: 6.0,
            iron_sword_damage: 7.0,
            sharpness_bonus: 1.25,
            critical_multiplier: 1.5,
            hurt_ticks: 10,
            // Clients reach three blocks from the eye. The rest allows for
            // movement that has not arrived yet.
            attack_reach: 3.5,
            // What the vanilla server allows, for the same reason.
            block_reach: 6.0,
            knockback: 6.0,
            sprint_knockback: 10.0,
            knockback_up: 6.0,
            safe_fall_blocks: 3.0,
            spawn_protection_ticks: 40,
            kill_credit_ticks: 200,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Healing {
    /// Ticks between natural healing steps. 0 turns it off.
    pub interval_ticks: i64,
    pub amount: f32,
}

impl Default for Healing {
    fn default() -> Self {
        Self {
            interval_ticks: 0,
            amount: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Speeds {
    /// High enough that there is no attack charge.
    pub attack_speed: f64,
}

impl Default for Speeds {
    fn default() -> Self {
        Self {
            attack_speed: 1024.0,
        }
    }
}

/// Vanilla arrow physics, in blocks and ticks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Projectiles {
    pub gravity: f64,
    pub drag: f64,
}

impl Default for Projectiles {
    fn default() -> Self {
        Self {
            gravity: 0.05,
            drag: 0.99,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Generators {
    pub iron_ticks: i64,
    pub iron_limit: i8,
    pub gold_ticks: i64,
    pub gold_limit: i8,
    pub diamond_ticks: i64,
    pub diamond_limit: i8,
    pub emerald_ticks: i64,
    pub emerald_limit: i8,
    /// How much faster the Iron Forge upgrade makes a base.
    pub forge_speed: i64,
}

impl Default for Generators {
    fn default() -> Self {
        Self {
            iron_ticks: 20,
            iron_limit: 48,
            gold_ticks: 80,
            gold_limit: 16,
            diamond_ticks: 600,
            diamond_limit: 8,
            emerald_ticks: 1_200,
            emerald_limit: 4,
            forge_speed: 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rounds {
    pub respawn_ticks: i64,
    /// How long the results stay before everyone returns to the lobby.
    pub results_ticks: i64,
    /// How long a thrown item cannot be picked up.
    pub pickup_delay_ticks: i64,
    pub item_lifetime_ticks: i64,
}

impl Default for Rounds {
    fn default() -> Self {
        Self {
            respawn_ticks: 100,
            results_ticks: 120,
            pickup_delay_ticks: 40,
            item_lifetime_ticks: 6_000,
        }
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
#[serde(deny_unknown_fields)]
pub struct Price {
    pub currency: Currency,
    pub amount: i8,
}

const fn price(currency: Currency, amount: i8) -> Price {
    Price { currency, amount }
}

/// The price of each product of the item shop, by its `/buy` name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Prices(pub BTreeMap<String, Price>);

/// The cost of each team upgrade, by its `/buy` name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UpgradeCosts(pub BTreeMap<String, Price>);

fn priced(list: &[(&str, Price)]) -> BTreeMap<String, Price> {
    list.iter()
        .map(|&(id, price)| (id.to_owned(), price))
        .collect()
}

impl Default for Prices {
    fn default() -> Self {
        use Currency::{Emerald, Gold, Iron};
        Self(priced(&[
            ("wool", price(Iron, 4)),
            ("clay", price(Iron, 12)),
            ("wood", price(Gold, 4)),
            ("obsidian", price(Emerald, 4)),
            ("stone_sword", price(Iron, 10)),
            ("iron_sword", price(Gold, 7)),
            ("shears", price(Iron, 20)),
            ("pickaxe", price(Iron, 10)),
            ("diamond_pickaxe", price(Gold, 12)),
        ]))
    }
}

impl Default for UpgradeCosts {
    fn default() -> Self {
        Self(priced(&[
            ("forge", price(Currency::Diamond, 2)),
            ("sharpness", price(Currency::Diamond, 4)),
        ]))
    }
}

impl Gameplay {
    /// The price of a product or upgrade. A file that lists only some keeps
    /// the default for the rest.
    pub fn price(&self, id: &str) -> Option<Price> {
        let listed = self.prices.0.get(id).or_else(|| self.upgrades.0.get(id));
        listed.copied().or_else(|| {
            let prices = Prices::default().0;
            let upgrades = UpgradeCosts::default().0;
            prices.get(id).or_else(|| upgrades.get(id)).copied()
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineStep {
    DiamondTwo,
    DiamondThree,
    EmeraldTwo,
    EmeraldThree,
    /// Every bed that is left breaks.
    BedsGone,
    /// Dragons attack.
    SuddenDeath,
    /// The match ends in a draw.
    TimeUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineEntry {
    /// Seconds after the start of the match.
    pub at_seconds: i64,
    pub step: TimelineStep,
}

/// What happens during a match, and when.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Timeline {
    pub events: Vec<TimelineEntry>,
}

impl Default for Timeline {
    fn default() -> Self {
        use TimelineStep::*;
        let events = [
            (6, DiamondTwo),
            (12, EmeraldTwo),
            (18, DiamondThree),
            (24, EmeraldThree),
            (30, BedsGone),
            (40, SuddenDeath),
            (50, TimeUp),
        ];
        Self {
            events: events
                .map(|(minute, step)| TimelineEntry {
                    at_seconds: minute * 60,
                    step,
                })
                .to_vec(),
        }
    }
}

/// `Gameplay::default()` as a file with comments. A test keeps them equal.
pub const GAMEPLAY_FILE: &str = r#"# Rustbed match rules. Times are in ticks, 20 to a second. Speeds are in blocks
# per second. A line left out takes its default. The `reload` command reads this
# again.

[combat]
health = 20.0
# Damage of one hit, in half hearts.
fist_damage = 1.0
wooden_sword_damage = 5.0
stone_sword_damage = 6.0
iron_sword_damage = 7.0
# Added by the Sharpened Swords upgrade.
sharpness_bonus = 1.25
critical_multiplier = 1.5
# After a hit, only the extra damage of a stronger one counts for this long.
hurt_ticks = 10
# Longest hit and longest block placing or digging, in blocks from the eye.
attack_reach = 3.5
block_reach = 6.0
# Speed given to a player who is hit: sideways, sideways after a sprint hit, up.
knockback = 6.0
sprint_knockback = 10.0
knockback_up = 6.0
safe_fall_blocks = 3.0
spawn_protection_ticks = 40
# A fall into the void counts for the last attacker for this long.
kill_credit_ticks = 200

[healing]
# Ticks between natural healing steps. 0 turns it off. Not used yet.
interval_ticks = 0
amount = 1.0

[speeds]
# High enough that there is no attack charge.
attack_speed = 1024.0

[projectiles]
# Per tick. Not used yet.
gravity = 0.05
drag = 0.99

[generators]
iron_ticks = 20
iron_limit = 48
gold_ticks = 80
gold_limit = 16
diamond_ticks = 600
diamond_limit = 8
emerald_ticks = 1200
emerald_limit = 4
# How much faster the Iron Forge upgrade makes a base.
forge_speed = 2

[rounds]
respawn_ticks = 100
results_ticks = 120
pickup_delay_ticks = 40
item_lifetime_ticks = 6000

# Item shop. Currencies: iron, gold, diamond, emerald.
[prices]
wool = { currency = "iron", amount = 4 }
clay = { currency = "iron", amount = 12 }
wood = { currency = "gold", amount = 4 }
obsidian = { currency = "emerald", amount = 4 }
stone_sword = { currency = "iron", amount = 10 }
iron_sword = { currency = "gold", amount = 7 }
shears = { currency = "iron", amount = 20 }
pickaxe = { currency = "iron", amount = 10 }
diamond_pickaxe = { currency = "gold", amount = 12 }

# Team upgrades.
[upgrades]
forge = { currency = "diamond", amount = 2 }
sharpness = { currency = "diamond", amount = 4 }

# What happens in a match and when, in seconds after its start. Listing any
# replaces the whole list. A match without "time_up" can go on for ever.
[[timeline.events]]
at_seconds = 360
step = "diamond_two"

[[timeline.events]]
at_seconds = 720
step = "emerald_two"

[[timeline.events]]
at_seconds = 1080
step = "diamond_three"

[[timeline.events]]
at_seconds = 1440
step = "emerald_three"

[[timeline.events]]
at_seconds = 1800
step = "beds_gone"

[[timeline.events]]
at_seconds = 2400
step = "sudden_death"

[[timeline.events]]
at_seconds = 3000
step = "time_up"
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commented_files_are_the_defaults() {
        let settings: Settings = toml::from_str(SETTINGS_FILE).unwrap();
        assert_eq!(settings, Settings::default());
        let gameplay: Gameplay = toml::from_str(GAMEPLAY_FILE).unwrap();
        assert_eq!(gameplay, Gameplay::default());
        // What is written can be read back.
        let written = toml::to_string(&gameplay).unwrap();
        assert_eq!(toml::from_str::<Gameplay>(&written).unwrap(), gameplay);
        let written = toml::to_string(&settings).unwrap();
        assert_eq!(toml::from_str::<Settings>(&written).unwrap(), settings);
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let text =
            "[combat]\nknockback = 8.0\n[prices]\nwool = { currency = \"gold\", amount = 1 }";
        let gameplay: Gameplay = toml::from_str(text).unwrap();
        assert_eq!(gameplay.combat.knockback, 8.0);
        assert_eq!(gameplay.combat.sprint_knockback, 10.0);
        assert_eq!(gameplay.price("wool").unwrap().currency, Currency::Gold);
        assert_eq!(gameplay.price("clay").unwrap().amount, 12);
    }
}
