//! The rules of `gameplay.toml` for bases, dragons, creatures, items, chat and
//! parties. Each has the least and the most that it may be.

use serde::{Deserialize, Serialize};

/// The longest time, a day.
const DAY: f64 = super::MAX_TICKS as f64;

/// The name of a rule, its value, and the least and the most it may be.
pub type Range = (&'static str, f64, f64, f64);

/// What the bed of a base does for its team.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bases {
    pub trap_range: f64,
    pub trap_ally_range: f64,
    pub trap_cooldown_ticks: i64,
    pub heal_range: f64,
}

impl Default for Bases {
    fn default() -> Self {
        Self {
            trap_range: 12.0,
            trap_ally_range: 20.0,
            trap_cooldown_ticks: 600,
            heal_range: 12.0,
        }
    }
}

impl Bases {
    pub fn ranges(&self) -> Vec<Range> {
        vec![
            ("trap_range", self.trap_range, 1.0, 64.0),
            ("trap_ally_range", self.trap_ally_range, 1.0, 64.0),
            (
                "trap_cooldown_ticks",
                self.trap_cooldown_ticks as f64,
                0.0,
                DAY,
            ),
            ("heal_range", self.heal_range, 1.0, 64.0),
        ]
    }
}

/// The dragons of sudden death.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Dragons {
    pub speed: f64,
    pub bite_range: f64,
    pub sight: f64,
    pub damage: f32,
    pub rest_ticks: i64,
    pub blocks_broken: usize,
}

impl Default for Dragons {
    fn default() -> Self {
        Self {
            speed: 0.6,
            bite_range: 4.0,
            sight: 45.0,
            damage: 10.0,
            rest_ticks: 100,
            blocks_broken: 4,
        }
    }
}

impl Dragons {
    pub fn ranges(&self) -> Vec<Range> {
        vec![
            ("speed", self.speed, 0.0, 4.0),
            ("bite_range", self.bite_range, 0.5, 16.0),
            ("sight", self.sight, 0.0, 256.0),
            ("damage", self.damage.into(), 0.0, 1000.0),
            ("rest_ticks", self.rest_ticks as f64, 0.0, DAY),
            ("blocks_broken", self.blocks_broken as f64, 0.0, 64.0),
        ]
    }
}

/// The Bed Bug and the Dream Defender.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Creatures {
    pub sight: f64,
    pub blow_ticks: i64,
    pub bed_bug_health: f32,
    pub bed_bug_damage: f32,
    pub bed_bug_speed: f64,
    pub bed_bug_seconds: i64,
    pub bed_bug_most: usize,
    pub dream_defender_health: f32,
    pub dream_defender_damage: f32,
    pub dream_defender_speed: f64,
    pub dream_defender_seconds: i64,
    pub dream_defender_most: usize,
}

impl Default for Creatures {
    fn default() -> Self {
        Self {
            sight: 24.0,
            blow_ticks: 20,
            bed_bug_health: 8.0,
            bed_bug_damage: 1.0,
            bed_bug_speed: 0.2,
            bed_bug_seconds: 15,
            bed_bug_most: 5,
            dream_defender_health: 100.0,
            dream_defender_damage: 5.0,
            dream_defender_speed: 0.14,
            dream_defender_seconds: 240,
            dream_defender_most: 3,
        }
    }
}

impl Creatures {
    pub fn ranges(&self) -> Vec<Range> {
        vec![
            ("sight", self.sight, 0.0, 128.0),
            ("blow_ticks", self.blow_ticks as f64, 1.0, DAY),
            ("bed_bug_health", self.bed_bug_health.into(), 1.0, 1024.0),
            ("bed_bug_damage", self.bed_bug_damage.into(), 0.0, 1000.0),
            ("bed_bug_speed", self.bed_bug_speed, 0.0, 2.0),
            ("bed_bug_seconds", self.bed_bug_seconds as f64, 1.0, 3600.0),
            ("bed_bug_most", self.bed_bug_most as f64, 1.0, 32.0),
            (
                "dream_defender_health",
                self.dream_defender_health.into(),
                1.0,
                1024.0,
            ),
            (
                "dream_defender_damage",
                self.dream_defender_damage.into(),
                0.0,
                1000.0,
            ),
            ("dream_defender_speed", self.dream_defender_speed, 0.0, 2.0),
            (
                "dream_defender_seconds",
                self.dream_defender_seconds as f64,
                1.0,
                3600.0,
            ),
            (
                "dream_defender_most",
                self.dream_defender_most as f64,
                1.0,
                32.0,
            ),
        ]
    }
}

/// What some items do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Items {
    /// What a punch puts into a chest.
    pub stored_by_punch: Vec<String>,
    pub milk_ticks: i64,
    /// 0 for no limit.
    pub water_ticks: i64,
    pub sponge_reach: i32,
    pub apple_regeneration_level: u8,
    pub apple_regeneration_ticks: i64,
    pub apple_absorption_ticks: i64,
    pub absorption_health: f32,
}

impl Default for Items {
    fn default() -> Self {
        Self {
            stored_by_punch: ["iron_ingot", "gold_ingot", "diamond", "emerald"]
                .map(str::to_owned)
                .to_vec(),
            milk_ticks: 600,
            water_ticks: 0,
            sponge_reach: 3,
            apple_regeneration_level: 2,
            apple_regeneration_ticks: 100,
            apple_absorption_ticks: 2400,
            absorption_health: 4.0,
        }
    }
}

impl Items {
    pub fn ranges(&self) -> Vec<Range> {
        vec![
            ("milk_ticks", self.milk_ticks as f64, 0.0, DAY),
            ("water_ticks", self.water_ticks as f64, 0.0, DAY),
            ("sponge_reach", self.sponge_reach.into(), 0.0, 16.0),
            (
                "apple_regeneration_level",
                self.apple_regeneration_level.into(),
                1.0,
                10.0,
            ),
            (
                "apple_regeneration_ticks",
                self.apple_regeneration_ticks as f64,
                0.0,
                DAY,
            ),
            (
                "apple_absorption_ticks",
                self.apple_absorption_ticks as f64,
                0.0,
                DAY,
            ),
            (
                "absorption_health",
                self.absorption_health.into(),
                0.0,
                100.0,
            ),
        ]
    }
}

/// What players may write.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Chat {
    pub longest: usize,
    pub burst: i64,
    pub pace_ticks: i64,
    pub repeat_ticks: i64,
    pub shout_ticks: i64,
}

impl Default for Chat {
    fn default() -> Self {
        Self {
            longest: 100,
            burst: 3,
            pace_ticks: 20,
            repeat_ticks: 100,
            shout_ticks: 600,
        }
    }
}

impl Chat {
    pub fn ranges(&self) -> Vec<Range> {
        vec![
            ("longest", self.longest as f64, 1.0, 256.0),
            ("burst", self.burst as f64, 1.0, 100.0),
            ("pace_ticks", self.pace_ticks as f64, 0.0, DAY),
            ("repeat_ticks", self.repeat_ticks as f64, 0.0, DAY),
            ("shout_ticks", self.shout_ticks as f64, 0.0, DAY),
        ]
    }
}

/// Where those who watch a match arrive when they go to a player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Spectating {
    pub behind: f64,
    pub above: f64,
}

impl Default for Spectating {
    fn default() -> Self {
        Self {
            behind: 3.0,
            above: 1.0,
        }
    }
}

impl Spectating {
    pub fn ranges(&self) -> Vec<Range> {
        vec![
            ("behind", self.behind, 0.0, 16.0),
            ("above", self.above, 0.0, 16.0),
        ]
    }
}

/// Parties and friends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Social {
    pub party_players: usize,
    pub party_invite_ticks: i64,
    pub party_away_ticks: i64,
    pub friends: usize,
    pub friend_requests: usize,
    pub friend_request_ticks: i64,
}

impl Default for Social {
    fn default() -> Self {
        Self {
            party_players: 16,
            party_invite_ticks: 1200,
            party_away_ticks: 6000,
            friends: 200,
            friend_requests: 10,
            friend_request_ticks: 6000,
        }
    }
}

impl Social {
    pub fn ranges(&self) -> Vec<Range> {
        vec![
            ("party_players", self.party_players as f64, 2.0, 128.0),
            (
                "party_invite_ticks",
                self.party_invite_ticks as f64,
                20.0,
                DAY,
            ),
            ("party_away_ticks", self.party_away_ticks as f64, 0.0, DAY),
            ("friends", self.friends as f64, 1.0, 1000.0),
            ("friend_requests", self.friend_requests as f64, 1.0, 100.0),
            (
                "friend_request_ticks",
                self.friend_request_ticks as f64,
                20.0,
                DAY,
            ),
        ]
    }
}
