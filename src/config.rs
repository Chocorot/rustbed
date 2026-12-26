//! Everything a host can change. The code reads these resources instead of
//! constants. `server::config_file` reads and checks the files.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use valence::prelude::{bevy_ecs, Resource};

/// What the F3 screen calls the server.
pub const SERVER_NAME: &str = "Rustbed";

/// A day, the longest time that a setting in ticks may name.
pub const MAX_TICKS: i64 = 20 * 60 * 60 * 24;

/// Server settings, `config.toml`.
#[derive(Resource, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub address: String,
    pub motd: String,
    pub max_players: usize,
    /// Look up skins by name where accounts are not checked.
    pub skins: bool,
    pub countdown_seconds: u32,
    /// The name of the map that is the lobby.
    pub lobby: String,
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
            skins: true,
            countdown_seconds: 10,
            lobby: "lobby".into(),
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
# Ask Mojang for the skin of a player's name where accounts are not checked, as
# on 127.0.0.1. With checked accounts the skin always comes along.
skins = true
# Seconds between enough players and the start of a match.
countdown_seconds = 10
# The map in maps/ where players arrive. /setlobby changes it.
lobby = "lobby"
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
    pub diamond_sword_damage: f32,
    pub sprint_knockback_up: f32,
    pub knockback_up_max: f32,
    pub motion_kept: f32,
    pub punch_knockback: f32,
    pub punch_knockback_up: f32,
    pub resistance_per_level: f32,
    pub strength_per_level: f32,
    pub rewind_ticks: i64,
    pub explosion_fall_multiplier: f32,
    pub smite_damage: f32,
    pub afk_ticks: i64,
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
            knockback: 8.0,
            sprint_knockback: 10.0,
            knockback_up: 8.0,
            safe_fall_blocks: 3.0,
            spawn_protection_ticks: 40,
            kill_credit_ticks: 200,
            diamond_sword_damage: 8.0,
            sprint_knockback_up: 2.0,
            knockback_up_max: 8.0,
            motion_kept: 0.5,
            punch_knockback: 12.0,
            punch_knockback_up: 2.0,
            resistance_per_level: 0.2,
            strength_per_level: 1.3,
            rewind_ticks: 6,
            explosion_fall_multiplier: 0.5,
            smite_damage: 10.0,
            afk_ticks: 1200,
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
            interval_ticks: 80,
            amount: 1.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Speeds {
    /// High enough that there is no attack charge.
    pub attack_speed: f64,
    pub movement: f64,
    pub speed_per_level: f64,
    pub slowness_per_level: f64,
    pub haste_per_level: f64,
    pub mining_leniency: f64,
    pub spectator_flying: f32,
    pub spectator_flying_step: f32,
}

impl Default for Speeds {
    fn default() -> Self {
        Self {
            attack_speed: 1024.0,
            movement: 0.1,
            speed_per_level: 0.2,
            slowness_per_level: 0.15,
            haste_per_level: 0.2,
            mining_leniency: 0.7,
            spectator_flying: 0.05,
            spectator_flying_step: 0.025,
        }
    }
}

/// Vanilla arrow physics, in blocks and ticks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Projectiles {
    pub gravity: f64,
    pub drag: f64,
    pub arrow_speed: f64,
    pub arrow_damage: f32,
    pub bow_full_ticks: i64,
    pub arrow_lifetime_ticks: i64,
    pub throw_speed: f64,
    pub throw_gravity: f64,
    pub throw_drag: f64,
    pub pearl_damage: f32,
    pub egg_blocks: u32,
    pub max_per_player: usize,
    pub fireball_speed: f64,
    pub fireball_acceleration: f64,
    pub fireball_drag: f64,
    pub fireball_cooldown_ticks: i64,
    pub fireball_lifetime_ticks: i64,
    pub fireball_power: f32,
    pub fireball_damage: f32,
    pub fireball_push: f64,
    pub fireball_push_up: f64,
    pub tnt_fuse_ticks: i64,
    pub tnt_power: f32,
    pub tnt_damage: f32,
    pub tnt_push: f64,
    pub tnt_push_up: f64,
    pub self_damage: f32,
    pub explosions_per_tick: usize,
    pub item_speed: f64,
    pub item_up: f64,
    pub item_gravity: f64,
    pub item_drag: f64,
}

impl Default for Projectiles {
    fn default() -> Self {
        Self {
            gravity: 0.05,
            drag: 0.99,
            arrow_speed: 3.0,
            arrow_damage: 2.0,
            bow_full_ticks: 20,
            arrow_lifetime_ticks: 1200,
            throw_speed: 1.5,
            throw_gravity: 0.03,
            throw_drag: 0.99,
            pearl_damage: 5.0,
            egg_blocks: 48,
            max_per_player: 32,
            fireball_speed: 1.0,
            fireball_acceleration: 0.1,
            fireball_drag: 0.95,
            fireball_cooldown_ticks: 10,
            fireball_lifetime_ticks: 200,
            fireball_power: 2.0,
            fireball_damage: 4.0,
            fireball_push: 1.3,
            fireball_push_up: 1.0,
            tnt_fuse_ticks: 52,
            tnt_power: 4.0,
            tnt_damage: 14.0,
            tnt_push: 1.2,
            tnt_push_up: 1.0,
            self_damage: 0.5,
            explosions_per_tick: 8,
            item_speed: 0.3,
            item_up: 0.1,
            item_gravity: 0.04,
            item_drag: 0.98,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Generators {
    /// Iron and gold at a forge, in Solo and Doubles.
    pub iron_ticks: i64,
    pub iron_limit: i8,
    pub gold_ticks: i64,
    pub gold_limit: i8,
    /// The same with teams of three or four.
    pub team_iron_ticks: i64,
    pub team_gold_ticks: i64,
    /// Diamonds at tiers I, II and III.
    pub diamond_ticks: i64,
    pub diamond_two_ticks: i64,
    pub diamond_three_ticks: i64,
    pub diamond_limit: i8,
    /// Emeralds at tiers I, II and III, in Solo and Doubles.
    pub emerald_ticks: i64,
    pub emerald_two_ticks: i64,
    pub emerald_three_ticks: i64,
    pub emerald_limit: i8,
    pub team_emerald_ticks: i64,
    pub team_emerald_two_ticks: i64,
    pub team_emerald_three_ticks: i64,
    /// How much faster the Golden and Emerald Forge make a base. Iron Forge is
    /// half way there, and Molten Forge one step beyond.
    pub forge_speed: i64,
    /// Emeralds at a base with the Emerald or Molten Forge.
    pub forge_emerald_ticks: i64,
    /// How long a new item lies there before anyone can take it.
    pub pickup_delay_ticks: i64,
}

impl Default for Generators {
    fn default() -> Self {
        Self {
            iron_ticks: 20,
            iron_limit: 48,
            gold_ticks: 80,
            gold_limit: 16,
            team_iron_ticks: 13,
            team_gold_ticks: 60,
            diamond_ticks: 600,
            diamond_two_ticks: 460,
            diamond_three_ticks: 240,
            diamond_limit: 4,
            emerald_ticks: 1_300,
            emerald_two_ticks: 1_000,
            emerald_three_ticks: 700,
            emerald_limit: 2,
            team_emerald_ticks: 1_120,
            team_emerald_two_ticks: 800,
            team_emerald_three_ticks: 560,
            forge_speed: 2,
            forge_emerald_ticks: 1_200,
            pickup_delay_ticks: 10,
        }
    }
}

impl Generators {
    /// Every setting with the least and the most it may be.
    pub fn ranges(&self) -> Vec<(&'static str, i64, i64, i64)> {
        let mut ranges = vec![
            ("forge_speed", self.forge_speed, 1, 1_000),
            ("pickup_delay_ticks", self.pickup_delay_ticks, 0, MAX_TICKS),
        ];
        for (name, ticks) in [
            ("iron_ticks", self.iron_ticks),
            ("gold_ticks", self.gold_ticks),
            ("team_iron_ticks", self.team_iron_ticks),
            ("team_gold_ticks", self.team_gold_ticks),
            ("diamond_ticks", self.diamond_ticks),
            ("diamond_two_ticks", self.diamond_two_ticks),
            ("diamond_three_ticks", self.diamond_three_ticks),
            ("emerald_ticks", self.emerald_ticks),
            ("emerald_two_ticks", self.emerald_two_ticks),
            ("emerald_three_ticks", self.emerald_three_ticks),
            ("team_emerald_ticks", self.team_emerald_ticks),
            ("team_emerald_two_ticks", self.team_emerald_two_ticks),
            ("team_emerald_three_ticks", self.team_emerald_three_ticks),
            ("forge_emerald_ticks", self.forge_emerald_ticks),
        ] {
            ranges.push((name, ticks, 1, MAX_TICKS));
        }
        for (name, limit) in [
            ("iron_limit", self.iron_limit),
            ("gold_limit", self.gold_limit),
            ("diamond_limit", self.diamond_limit),
            ("emerald_limit", self.emerald_limit),
        ] {
            ranges.push((name, limit.into(), 1, 127));
        }
        ranges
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
    pub rejoin_ticks: i64,
    pub split_radius: f64,
    pub merge_radius: f64,
}

impl Default for Rounds {
    fn default() -> Self {
        Self {
            respawn_ticks: 100,
            results_ticks: 120,
            pickup_delay_ticks: 40,
            item_lifetime_ticks: 6_000,
            rejoin_ticks: 3600,
            split_radius: 2.0,
            merge_radius: 0.75,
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
    /// The amount in modes with teams of three or four, where it differs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_amount: Option<i8>,
}

const fn price(currency: Currency, amount: i8) -> Price {
    Price {
        currency,
        amount,
        team_amount: None,
    }
}

/// A price that is higher or lower for teams of three or four.
const fn by_team(currency: Currency, amount: i8, team: i8) -> Price {
    Price {
        currency,
        amount,
        team_amount: Some(team),
    }
}

/// The price of each product of the item shop, by its `id`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Prices(pub BTreeMap<String, Price>);

/// The cost of each team upgrade, by its `id`.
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
            ("glass", price(Iron, 12)),
            ("end_stone", price(Iron, 24)),
            ("ladder", price(Iron, 4)),
            ("wood", price(Gold, 4)),
            ("obsidian", price(Emerald, 4)),
            ("stone_sword", price(Iron, 10)),
            ("iron_sword", price(Gold, 7)),
            ("diamond_sword", by_team(Emerald, 3, 4)),
            ("stick", price(Gold, 5)),
            ("chain_armor", price(Iron, 40)),
            ("iron_armor", price(Gold, 12)),
            ("diamond_armor", price(Emerald, 6)),
            ("shears", price(Iron, 20)),
            ("pickaxe", price(Iron, 10)),
            ("iron_pickaxe", price(Iron, 10)),
            ("golden_pickaxe", price(Gold, 3)),
            ("diamond_pickaxe", price(Gold, 6)),
            ("axe", price(Iron, 10)),
            ("stone_axe", price(Iron, 10)),
            ("iron_axe", price(Gold, 3)),
            ("diamond_axe", price(Gold, 6)),
            ("arrows", price(Gold, 2)),
            ("bow", price(Gold, 12)),
            ("power_bow", price(Gold, 20)),
            ("punch_bow", price(Emerald, 6)),
            ("speed", price(Emerald, 1)),
            ("jump", price(Emerald, 1)),
            ("invisibility", price(Emerald, 2)),
            ("golden_apple", price(Gold, 3)),
            ("bedbug", price(Iron, 30)),
            ("dream_defender", price(Iron, 120)),
            ("fireball", price(Iron, 40)),
            ("tnt", by_team(Gold, 4, 8)),
            ("ender_pearl", price(Emerald, 4)),
            ("water_bucket", price(Gold, 3)),
            ("bridge_egg", by_team(Emerald, 2, 1)),
            ("magic_milk", price(Gold, 4)),
            ("sponge", price(Gold, 3)),
            ("popup_tower", price(Iron, 24)),
            ("compass", price(Emerald, 2)),
        ]))
    }
}

impl Default for UpgradeCosts {
    fn default() -> Self {
        let diamonds = |amount, team| by_team(Currency::Diamond, amount, team);
        let trap = |amount| price(Currency::Diamond, amount);
        Self(priced(&[
            ("sharpness", diamonds(4, 8)),
            ("protection_1", diamonds(2, 5)),
            ("protection_2", diamonds(4, 10)),
            ("protection_3", diamonds(8, 20)),
            ("protection_4", diamonds(16, 30)),
            ("haste_1", diamonds(2, 4)),
            ("haste_2", diamonds(4, 6)),
            ("forge_1", diamonds(2, 4)),
            ("forge_2", diamonds(4, 8)),
            ("forge_3", diamonds(6, 12)),
            ("forge_4", diamonds(8, 16)),
            ("heal_pool", diamonds(1, 3)),
            ("dragon_buff", price(Currency::Diamond, 5)),
            // By how many traps the team has queued, with this one.
            ("trap_1", trap(1)),
            ("trap_2", trap(2)),
            ("trap_3", trap(4)),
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

    /// What something costs in a mode with teams of this size.
    pub fn cost(&self, id: &str, team_size: usize) -> Option<Price> {
        let mut price = self.price(id)?;
        if team_size >= 3 {
            price.amount = price.team_amount.unwrap_or(price.amount);
        }
        Some(price)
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
# Speed given to a player who is hit: sideways and up, and what a sprint hit
# or each level of Knockback adds to both (see sprint_knockback_up).
knockback = 8.0
sprint_knockback = 10.0
knockback_up = 8.0
safe_fall_blocks = 3.0
spawn_protection_ticks = 40
# A fall into the void counts for the last attacker for this long.
kill_credit_ticks = 200
diamond_sword_damage = 8.0
sprint_knockback_up = 2.0
# The most upward speed a hit may leave.
knockback_up_max = 8.0
# The part of their own speed that a hit player keeps, from 0 to 1.
motion_kept = 0.5
# Extra sideways and upward speed for each level of Punch on a bow.
punch_knockback = 12.0
punch_knockback_up = 2.0
# Damage that each level of Resistance takes away, as a part.
resistance_per_level = 0.2
# Melee damage that each level of Strength adds, as a part (1.8: 1.3).
strength_per_level = 1.3
# Most ticks a hit may look back at where its target was, to allow for ping.
rewind_ticks = 6
# Fall damage after being thrown by an explosion, as a part. A guess.
explosion_fall_multiplier = 0.5
# Damage of the lightning of /smite, in half hearts. Armor does not help.
smite_damage = 10.0
# A player who does nothing for this long is reported as away from keys.
afk_ticks = 1200

[healing]
# Ticks between natural healing steps. 0 turns it off.
interval_ticks = 80
amount = 1.0

[speeds]
# High enough that there is no attack charge.
attack_speed = 1024.0
# The walking speed attribute, and what each level of Speed adds or of
# Slowness takes, as a part.
movement = 0.1
speed_per_level = 0.2
slowness_per_level = 0.15
# Mining speed that each level of Haste adds, as a part.
haste_per_level = 0.2
# The part of the vanilla breaking time that a dig must take. Lower forgives
# more lag; vanilla uses 0.7.
mining_leniency = 0.7
# Flying speed of spectators at speed 0, and what each of the four speed
# settings adds.
spectator_flying = 0.05
spectator_flying_step = 0.025

[projectiles]
# In blocks and ticks. Gravity and drag of an arrow.
gravity = 0.05
drag = 0.99
# Arrow speed at full draw, and damage for each block per tick of speed.
arrow_speed = 3.0
arrow_damage = 2.0
# Ticks to draw a bow fully.
bow_full_ticks = 20
# How long an arrow stuck in a block stays.
arrow_lifetime_ticks = 1200
# Ender pearls, eggs and snowballs.
throw_speed = 1.5
throw_gravity = 0.03
throw_drag = 0.99
# Fall damage that landing an ender pearl does.
pearl_damage = 5.0
# Most wool blocks that a bridge egg lays. A guess.
egg_blocks = 48
# Most arrows and thrown things of one player in the world at once.
max_per_player = 32
# A fireball starts this fast, gains `acceleration` each tick and keeps
# `fireball_drag` of its speed. Its cooldown and power are guesses.
fireball_speed = 1.0
fireball_acceleration = 0.1
fireball_drag = 0.95
fireball_cooldown_ticks = 10
fireball_lifetime_ticks = 200
# Explosions: power sets the radius and which blocks break, damage is the
# most health taken, push the speed given in blocks per tick. All guesses
# for Bed Wars; vanilla TNT has power 4.
fireball_power = 2.0
fireball_damage = 4.0
fireball_push = 1.3
fireball_push_up = 1.0
tnt_fuse_ticks = 52
tnt_power = 4.0
tnt_damage = 14.0
tnt_push = 1.2
tnt_push_up = 1.0
# The part of their own explosion damage that a player takes. A guess.
self_damage = 0.5
# More explosions than this wait for the next tick.
explosions_per_tick = 8
# Thrown items: speed along the look and upward, gravity and drag.
item_speed = 0.3
item_up = 0.1
item_gravity = 0.04
item_drag = 0.98

# For maps whose own map.toml does not say it. Iron and gold at each forge. The
# "team_" lines are for teams of three or four.
[generators]
iron_ticks = 20
iron_limit = 48
gold_ticks = 80
gold_limit = 16
team_iron_ticks = 13
team_gold_ticks = 60
# Tiers II and III come with the timeline.
diamond_ticks = 600
diamond_two_ticks = 460
diamond_three_ticks = 240
diamond_limit = 4
emerald_ticks = 1300
emerald_two_ticks = 1000
emerald_three_ticks = 700
emerald_limit = 2
team_emerald_ticks = 1120
team_emerald_two_ticks = 800
team_emerald_three_ticks = 560
# How much faster the Golden and Emerald Forge make a base. Iron Forge is half
# way there, and Molten Forge one step beyond.
forge_speed = 2
# Emeralds at a base with the Emerald or Molten Forge.
forge_emerald_ticks = 1200
# How long a new item lies there before anyone can take it.
pickup_delay_ticks = 10

[rounds]
respawn_ticks = 100
results_ticks = 120
pickup_delay_ticks = 40
item_lifetime_ticks = 6000
# How long a player who left keeps their place while their bed stands. 0: never.
rejoin_ticks = 3600
# Teammates this close to a generator each get what is picked up there.
# 0 turns it off.
split_radius = 2.0
# Equal dropped items this close together become one stack.
merge_radius = 0.75

# Item shop. Currencies: iron, gold, diamond, emerald. team_amount is the
# amount with teams of three or four.
[prices]
wool = { currency = "iron", amount = 4 }
clay = { currency = "iron", amount = 12 }
glass = { currency = "iron", amount = 12 }
end_stone = { currency = "iron", amount = 24 }
ladder = { currency = "iron", amount = 4 }
wood = { currency = "gold", amount = 4 }
obsidian = { currency = "emerald", amount = 4 }
stone_sword = { currency = "iron", amount = 10 }
iron_sword = { currency = "gold", amount = 7 }
diamond_sword = { currency = "emerald", amount = 3, team_amount = 4 }
stick = { currency = "gold", amount = 5 }
chain_armor = { currency = "iron", amount = 40 }
iron_armor = { currency = "gold", amount = 12 }
diamond_armor = { currency = "emerald", amount = 6 }
shears = { currency = "iron", amount = 20 }
pickaxe = { currency = "iron", amount = 10 }
iron_pickaxe = { currency = "iron", amount = 10 }
golden_pickaxe = { currency = "gold", amount = 3 }
diamond_pickaxe = { currency = "gold", amount = 6 }
axe = { currency = "iron", amount = 10 }
stone_axe = { currency = "iron", amount = 10 }
iron_axe = { currency = "gold", amount = 3 }
diamond_axe = { currency = "gold", amount = 6 }
arrows = { currency = "gold", amount = 2 }
bow = { currency = "gold", amount = 12 }
power_bow = { currency = "gold", amount = 20 }
punch_bow = { currency = "emerald", amount = 6 }
speed = { currency = "emerald", amount = 1 }
jump = { currency = "emerald", amount = 1 }
invisibility = { currency = "emerald", amount = 2 }
golden_apple = { currency = "gold", amount = 3 }
bedbug = { currency = "iron", amount = 30 }
dream_defender = { currency = "iron", amount = 120 }
fireball = { currency = "iron", amount = 40 }
tnt = { currency = "gold", amount = 4, team_amount = 8 }
ender_pearl = { currency = "emerald", amount = 4 }
water_bucket = { currency = "gold", amount = 3 }
bridge_egg = { currency = "emerald", amount = 2, team_amount = 1 }
magic_milk = { currency = "gold", amount = 4 }
sponge = { currency = "gold", amount = 3 }
popup_tower = { currency = "iron", amount = 24 }
compass = { currency = "emerald", amount = 2 }

# Team upgrades. A trap costs more the more the team has queued.
[upgrades]
sharpness = { currency = "diamond", amount = 4, team_amount = 8 }
protection_1 = { currency = "diamond", amount = 2, team_amount = 5 }
protection_2 = { currency = "diamond", amount = 4, team_amount = 10 }
protection_3 = { currency = "diamond", amount = 8, team_amount = 20 }
protection_4 = { currency = "diamond", amount = 16, team_amount = 30 }
haste_1 = { currency = "diamond", amount = 2, team_amount = 4 }
haste_2 = { currency = "diamond", amount = 4, team_amount = 6 }
forge_1 = { currency = "diamond", amount = 2, team_amount = 4 }
forge_2 = { currency = "diamond", amount = 4, team_amount = 8 }
forge_3 = { currency = "diamond", amount = 6, team_amount = 12 }
forge_4 = { currency = "diamond", amount = 8, team_amount = 16 }
heal_pool = { currency = "diamond", amount = 1, team_amount = 3 }
dragon_buff = { currency = "diamond", amount = 5 }
trap_1 = { currency = "diamond", amount = 1 }
trap_2 = { currency = "diamond", amount = 2 }
trap_3 = { currency = "diamond", amount = 4 }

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
