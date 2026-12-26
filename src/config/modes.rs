//! The game modes as a host writes them, `modes.toml`. `arena::Mode` is one that
//! is played.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::Mistakes;

/// The included modes, with comments. A test keeps them equal to those that
/// `arena::Mode` has names for.
pub const MODES_FILE: &str = include_str!("modes.toml");

/// The window of `/stats` has a row for them.
pub const MOST_MODES: usize = 9;
const TEAMS: std::ops::RangeInclusive<usize> = 2..=8;
const PLAYERS: std::ops::RangeInclusive<usize> = 1..=16;
const NAME: usize = 24;

/// Which of the two prices in `shop.toml` counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Prices {
    Price,
    TeamPrice,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModeSpec {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub words: Vec<String>,
    pub teams: usize,
    pub players: usize,
    prices: Option<Prices>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModesFile {
    mode: Option<Vec<ModeSpec>>,
}

impl ModeSpec {
    pub fn prices(&self) -> Prices {
        self.prices.unwrap_or(if self.players >= 3 {
            Prices::TeamPrice
        } else {
            Prices::Price
        })
    }

    /// All that players can type for it.
    pub fn all_words(&self) -> impl Iterator<Item = &str> {
        let words = self.words.iter().map(String::as_str);
        [self.id.as_str(), self.name.as_str()]
            .into_iter()
            .chain(words)
    }
}

/// The included modes.
pub fn included_modes() -> Vec<ModeSpec> {
    let file: ModesFile = toml::from_str(MODES_FILE).expect("the modes can be read");
    file.mode.expect("a list of modes")
}

/// The modes of a file. With errors the result is not to be used.
pub fn build_modes(file: ModesFile, errors: &mut Mistakes) -> Vec<ModeSpec> {
    let Some(modes) = file.mode else {
        return included_modes();
    };
    let mut wrong = |key: String, why: String| errors.push((key, why));
    if modes.is_empty() || modes.len() > MOST_MODES {
        let why = format!("there must be 1 to {MOST_MODES} modes.");
        wrong("mode".to_owned(), why);
    }
    let mut seen = HashSet::new();
    for (index, mode) in modes.iter().enumerate() {
        let key = |name: &str| format!("mode.{index}.{name}");
        let word = |word: &str| {
            // A number alone means a match in some commands.
            crate::maps::valid_id(word) && !word.chars().all(|c| c.is_ascii_digit())
        };
        let id_why = "must have 1 to 32 of the characters a-z, 0-9, _ and -, not only digits.";
        if !word(&mode.id) {
            wrong(key("id"), id_why.to_owned());
        }
        if !mode.words.iter().all(|one| word(one)) {
            wrong(key("words"), id_why.to_owned());
        }
        let fine = |c: char| !c.is_control() && c != '§' && c != '{' && c != '}' && c != '&';
        if !(1..=NAME).contains(&mode.name.chars().count())
            || !mode.name.chars().all(fine)
            || mode.name.trim().is_empty()
        {
            let why = format!("must have 1 to {NAME} plain letters, without colors.");
            wrong(key("name"), why);
        }
        if !TEAMS.contains(&mode.teams) {
            wrong(key("teams"), "must be from 2 to 8.".to_owned());
        }
        if !PLAYERS.contains(&mode.players) {
            wrong(key("players"), "must be from 1 to 16.".to_owned());
        }
        let own: HashSet<_> = mode.all_words().map(str::to_lowercase).collect();
        if let Some(twice) = own.iter().find(|word| seen.contains(*word)) {
            wrong(
                key("id"),
                format!("{twice:?} already means another mode. Check id, name and words."),
            );
        }
        seen.extend(own);
    }
    modes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena::Mode;

    fn build(text: &str) -> (Vec<ModeSpec>, Mistakes) {
        let mut errors = Vec::new();
        let modes = build_modes(toml::from_str(text).unwrap(), &mut errors);
        (modes, errors)
    }

    #[test]
    fn the_included_modes_are_those_of_the_code() {
        let (modes, errors) = build(MODES_FILE);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(modes, included_modes());
        assert_eq!(build("").0, modes);
        assert_eq!(modes.len(), Mode::all().len());
        for (spec, mode) in modes.iter().zip(Mode::all()) {
            assert!(mode.is(spec), "{mode:?}");
        }
        assert_eq!(Mode::all()[4], Mode::FourVsFour);
    }

    #[test]
    fn the_modes_in_the_comments_work() {
        let text = MODES_FILE.replace("\n#[[", "\n[[");
        let keys = ["id", "name", "teams", "players"];
        let text = keys.iter().fold(text, |text, key| {
            text.replace(&format!("\n#{key} = "), &format!("\n{key} = "))
        });
        let (modes, errors) = build(&text);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(modes.len(), 7);
        let duel = Mode::of(&modes[5]);
        assert_eq!((duel.short(), duel.capacity()), ("1v1", 2));
        assert_eq!(duel.prices(), Prices::Price);
    }

    #[test]
    fn mistakes_are_named() {
        let mode = |id: &str, name: &str, rest: &str| {
            format!("[[mode]]\nid = \"{id}\"\nname = \"{name}\"\n{rest}\n")
        };
        let fine = "teams = 3\nplayers = 5";
        assert!(build(&mode("a", "A", fine)).1.is_empty());
        for (text, key) in [
            ("mode = []".to_owned(), "mode"),
            (mode("a", "A", fine).repeat(10), "mode"),
            (mode("7", "A", fine), "mode.0.id"),
            (mode("A b", "A", fine), "mode.0.id"),
            (mode("a", "", fine), "mode.0.name"),
            (mode("a", "&cA", fine), "mode.0.name"),
            (mode("a", "A", "teams = 9\nplayers = 1"), "mode.0.teams"),
            (mode("a", "A", "teams = 1\nplayers = 1"), "mode.0.teams"),
            (mode("a", "A", "teams = 2\nplayers = 17"), "mode.0.players"),
            (
                mode("a", "A", fine) + &mode("b", "B", &format!("{fine}\nwords = [\"a\"]")),
                "mode.1.id",
            ),
            (mode("a", "A", fine) + &mode("b", "a", fine), "mode.1.id"),
        ] {
            let errors = build(&text).1;
            assert!(errors.iter().any(|(k, _)| k == key), "{text}: {errors:?}");
        }
    }
}
