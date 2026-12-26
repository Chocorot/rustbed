//! What a match gives, `rewards.toml`: experience, levels, titles and daily
//! challenges. The defaults are only in the file.

use std::collections::BTreeMap;

use serde::Deserialize;
use valence::prelude::{bevy_ecs, Resource};

use super::Mistakes;
use crate::template::Template;

/// The default rewards, with comments.
pub const REWARDS_FILE: &str = include_str!("rewards.toml");

/// The most experience for one thing, and for one level.
const MOST_XP: u64 = 1_000_000;
const LEVELS: usize = 100;
/// The window of `/stats` shows all of them.
const TITLES: usize = 30;
const CHALLENGES: usize = 10;
const NAME: usize = 48;

/// Something that is counted for a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Games,
    Wins,
    Kills,
    FinalKills,
    AllKills,
    Beds,
    Assists,
    /// The best one.
    Streak,
    Level,
}

impl Count {
    const ALL: [(&'static str, Self); 9] = [
        ("games", Self::Games),
        ("wins", Self::Wins),
        ("kills", Self::Kills),
        ("final_kills", Self::FinalKills),
        ("all_kills", Self::AllKills),
        ("beds", Self::Beds),
        ("assists", Self::Assists),
        ("streak", Self::Streak),
        ("level", Self::Level),
    ];
}

/// Experience for what someone did in a match.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Xp {
    pub minute: u64,
    pub kill: u64,
    pub final_kill: u64,
    pub bed: u64,
    pub win: u64,
    pub first_win: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Title {
    pub id: String,
    /// As chat and the tab list show it.
    pub shown: String,
    pub how: String,
    pub needs: Vec<(Count, u32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Challenge {
    pub id: String,
    pub name: String,
    pub count: Count,
    pub goal: u32,
    pub xp: u64,
}

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Rewards {
    pub xp: Xp,
    level_costs: Vec<u64>,
    pub titles: Vec<Title>,
    pub challenges: Vec<Challenge>,
}

/// The file as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RewardsFile {
    level_costs: Option<Vec<u64>>,
    xp: Option<BTreeMap<String, u64>>,
    title: Option<Vec<RawTitle>>,
    challenge: Option<Vec<RawChallenge>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTitle {
    id: String,
    name: String,
    text: String,
    needs: BTreeMap<String, u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChallenge {
    id: String,
    name: String,
    needs: BTreeMap<String, u32>,
    xp: u64,
}

impl Default for Rewards {
    fn default() -> Self {
        let empty = Self {
            xp: Xp::default(),
            level_costs: vec![1],
            titles: Vec::new(),
            challenges: Vec::new(),
        };
        let mut errors = Vec::new();
        let file = toml::from_str(REWARDS_FILE).expect("the rewards can be read");
        let rewards = empty.with(file, &mut errors);
        assert!(errors.is_empty(), "the default rewards: {errors:?}");
        rewards
    }
}

/// Checks a list of things with ids, and gives the key of each.
fn check_ids<'a>(list: &str, ids: impl Iterator<Item = &'a str>, errors: &mut Mistakes) {
    let mut seen = Vec::new();
    for (index, id) in ids.enumerate() {
        let key = format!("{list}.{index}.id");
        if !crate::maps::valid_id(id) || id == "none" {
            let why = "must have 1 to 32 of the characters a-z, 0-9, _ and -, and not be \"none\".";
            errors.push((key, why.to_owned()));
        } else if seen.contains(&id) {
            errors.push((key, format!("{id} is there twice.")));
        }
        seen.push(id);
    }
}

fn words(key: String, text: &str, errors: &mut Mistakes) -> String {
    let letters = text.chars().count();
    if letters == 0 || letters > NAME {
        errors.push((key, format!("must have 1 to {NAME} letters.")));
        return String::new();
    }
    match Template::new(text, &[]) {
        Ok(text) => text.fill(|_| String::new()),
        Err(why) => {
            errors.push((key, format!("is wrong: {why}.")));
            String::new()
        }
    }
}

/// What has to be reached, of the first `known` counts.
fn needs(
    key: &str,
    raw: &BTreeMap<String, u32>,
    known: usize,
    errors: &mut Mistakes,
) -> Vec<(Count, u32)> {
    let known = &Count::ALL[..known];
    let mut found = Vec::new();
    for (name, &goal) in raw {
        let key = format!("{key}.{name}");
        match known.iter().find(|(word, _)| word == name) {
            Some(_) if goal == 0 => errors.push((key, "must be at least 1.".to_owned())),
            Some((_, count)) => found.push((*count, goal)),
            None => {
                let known: Vec<_> = known.iter().map(|(word, _)| *word).collect();
                let why = format!("is not counted. Use one of {}.", known.join(", "));
                errors.push((key, why));
            }
        }
    }
    found
}

fn check_xp(key: String, xp: u64, errors: &mut Mistakes) {
    if xp > MOST_XP {
        errors.push((key, format!("must be at most {MOST_XP}.")));
    }
}

impl Rewards {
    /// The rewards of a file. With errors the result is not to be used.
    pub fn build(file: RewardsFile, errors: &mut Mistakes) -> Self {
        Self::default().with(file, errors)
    }

    fn with(mut self, file: RewardsFile, errors: &mut Mistakes) -> Self {
        for (name, value) in file.xp.into_iter().flatten() {
            let key = format!("xp.{name}");
            let place = match name.as_str() {
                "minute" => &mut self.xp.minute,
                "kill" => &mut self.xp.kill,
                "final_kill" => &mut self.xp.final_kill,
                "bed" => &mut self.xp.bed,
                "win" => &mut self.xp.win,
                "first_win" => &mut self.xp.first_win,
                _ => {
                    let why = "is nothing here. Check the spelling.".to_owned();
                    errors.push((key, why));
                    continue;
                }
            };
            *place = value;
            check_xp(key, value, errors);
        }
        if let Some(costs) = file.level_costs {
            if costs.is_empty()
                || costs.len() > LEVELS
                || costs.iter().any(|cost| !(1..=MOST_XP).contains(cost))
            {
                let why = format!("must have 1 to {LEVELS} numbers from 1 to {MOST_XP}.");
                errors.push(("level_costs".to_owned(), why));
            } else {
                self.level_costs = costs;
            }
        }
        if let Some(titles) = file.title {
            check_ids("title", titles.iter().map(|t| t.id.as_str()), errors);
            if titles.len() > TITLES {
                let why = format!("there can be at most {TITLES} titles.");
                errors.push(("title".to_owned(), why));
            }
            let title = |(index, raw): (usize, RawTitle)| {
                let key = |name| format!("title.{index}.{name}");
                if raw.needs.is_empty() {
                    errors.push((key("needs"), "must name at least one count.".to_owned()));
                }
                Title {
                    shown: words(key("name"), &raw.name, errors),
                    how: words(key("text"), &raw.text, errors),
                    needs: needs(&key("needs"), &raw.needs, Count::ALL.len(), errors),
                    id: raw.id,
                }
            };
            self.titles = titles.into_iter().enumerate().map(title).collect();
        }
        if let Some(challenges) = file.challenge {
            check_ids(
                "challenge",
                challenges.iter().map(|c| c.id.as_str()),
                errors,
            );
            if challenges.len() > CHALLENGES {
                let why = format!("there can be at most {CHALLENGES} challenges.");
                errors.push(("challenge".to_owned(), why));
            }
            let challenge = |(index, raw): (usize, RawChallenge)| {
                let key = |name| format!("challenge.{index}.{name}");
                // A level or a streak is nothing that one match adds to.
                let needs = needs(&key("needs"), &raw.needs, Count::ALL.len() - 2, errors);
                if raw.needs.len() != 1 {
                    errors.push((key("needs"), "must name one count.".to_owned()));
                }
                check_xp(key("xp"), raw.xp, errors);
                let (count, goal) = needs.first().copied().unwrap_or((Count::Games, 1));
                Challenge {
                    name: words(key("name"), &raw.name, errors),
                    id: raw.id,
                    count,
                    goal,
                    xp: raw.xp,
                }
            };
            self.challenges = challenges.into_iter().enumerate().map(challenge).collect();
        }
        self
    }

    /// The experience that a level takes, from level 1 up.
    pub fn level_cost(&self, level: u32) -> u64 {
        let index = (level.max(1) - 1) as usize;
        self.level_costs[index.min(self.level_costs.len() - 1)]
    }

    /// The level of an amount of experience, and how far it is into that level.
    pub fn level(&self, xp: u64) -> (u32, u64) {
        let (&last, first) = self.level_costs.split_last().expect("a cost");
        let mut level = 1;
        let mut left = xp;
        for &cost in first {
            if left < cost {
                return (level, left);
            }
            left -= cost;
            level += 1;
        }
        let more = u32::try_from(left / last).unwrap_or(u32::MAX - level);
        (level.saturating_add(more), left % last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(text: &str) -> (Rewards, Mistakes) {
        let mut errors = Vec::new();
        let rewards = Rewards::build(toml::from_str(text).unwrap(), &mut errors);
        (rewards, errors)
    }

    #[test]
    fn levels_cost_what_they_did() {
        let rewards = Rewards::default();
        assert_eq!(build("").0, rewards);
        assert_eq!(rewards.level(0), (1, 0));
        assert_eq!(rewards.level(499), (1, 499));
        assert_eq!(rewards.level(500), (2, 0));
        assert_eq!(rewards.level(500 + 1000 + 2000 + 3500), (5, 0));
        assert_eq!(rewards.level(500 + 1000 + 2000 + 3500 + 5001), (6, 1));
        let costs = [1, 2, 3, 4, 5, 6, 99].map(|level| rewards.level_cost(level));
        assert_eq!(costs, [500, 1000, 2000, 3500, 5000, 5000, 5000]);
        rewards.level(u64::MAX);
        assert_eq!(build("level_costs = [10]").0.level(25), (3, 5));
    }

    #[test]
    fn own_rewards_are_used_and_mistakes_named() {
        let (rewards, errors) = build(
            "title = []\n[xp]\nkill = 9\n[[challenge]]\nid = \"help\"\nname = \"Help\"\n\
             needs = { assists = 3 }\nxp = 5",
        );
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((rewards.xp.kill, rewards.xp.bed), (9, 50));
        assert!(rewards.titles.is_empty());
        assert_eq!(rewards.challenges.len(), 1);
        assert_eq!(rewards.challenges[0].count, Count::Assists);

        let title = |id: &str, name: &str, needs: &str| {
            format!("[[title]]\nid = \"{id}\"\nname = \"{name}\"\ntext = \"x\"\nneeds = {needs}")
        };
        for (text, key) in [
            ("level_costs = []".to_owned(), "level_costs"),
            ("level_costs = [5, 0]".to_owned(), "level_costs"),
            ("[xp]\nkil = 1".to_owned(), "xp.kil"),
            ("[xp]\nkill = 1000001".to_owned(), "xp.kill"),
            (title("none", "a", "{ wins = 1 }"), "title.0.id"),
            (title("A b", "a", "{ wins = 1 }"), "title.0.id"),
            (title("a", "", "{ wins = 1 }"), "title.0.name"),
            (title("a", "{b}", "{ wins = 1 }"), "title.0.name"),
            (title("a", "a", "{ }"), "title.0.needs"),
            (title("a", "a", "{ wins = 0 }"), "title.0.needs.wins"),
            (title("a", "a", "{ luck = 1 }"), "title.0.needs.luck"),
            (
                "[[challenge]]\nid = \"a\"\nname = \"a\"\nxp = 1\nneeds = { level = 2 }".to_owned(),
                "challenge.0.needs.level",
            ),
            (
                "[[challenge]]\nid = \"a\"\nname = \"a\"\nxp = 1\nneeds = { wins = 2, beds = 1 }"
                    .to_owned(),
                "challenge.0.needs",
            ),
        ] {
            let errors = build(&text).1;
            assert!(errors.iter().any(|(k, _)| k == key), "{text}: {errors:?}");
        }
        let twice = format!(
            "{}\n{}",
            title("a", "a", "{ wins = 1 }"),
            title("a", "b", "{ wins = 1 }")
        );
        assert_eq!(build(&twice).1[0].0, "title.1.id");
    }
}
