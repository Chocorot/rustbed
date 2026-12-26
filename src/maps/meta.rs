//! `map.toml`, beside a map: what players call it, who made it, which modes are
//! played on it, where nothing can be placed and how fast its generators are. It
//! is written once if it is missing.

use std::path::Path;

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use toml::Table;
use toml_edit::{value, DocumentMut};

use super::check::Findings;
use super::files::Files;
use crate::arena::Mode;
use crate::config::Generators;

const HEADER: &str = "# About this map. Delete the file to have it written again.\n\
                      # modes: solo, doubles, 3v3v3v3, 4v4v4v4, 4v4. Empty means every\n\
                      # mode that fits the number of bases.\n";

/// The settings of a map as they are first written, with comments. The tools
/// that make the included maps add the same text.
const SETTINGS: &str = include_str!("settings.toml");

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub name: String,
    pub author: String,
    pub modes: Vec<String>,
    protection: Table,
    generators: Table,
    /// Lines that mean nothing, such as a misspelled one.
    #[serde(flatten)]
    pub other: Table,
}

/// How far around each place nothing can be put.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Protection {
    pub spawn: i32,
    pub generator: i32,
    pub shop: i32,
    pub diamond: i32,
    pub emerald: i32,
    pub bed_free: i32,
}

impl Default for Protection {
    fn default() -> Self {
        Self {
            spawn: 5,
            generator: 5,
            shop: 2,
            diamond: 3,
            emerald: 3,
            bed_free: 4,
        }
    }
}

impl Protection {
    fn ranges(&self) -> Vec<(&'static str, i64, i64, i64)> {
        [
            ("spawn", self.spawn),
            ("generator", self.generator),
            ("shop", self.shop),
            ("diamond", self.diamond),
            ("emerald", self.emerald),
            ("bed_free", self.bed_free),
        ]
        .map(|(name, blocks)| (name, blocks.into(), 0, 32))
        .into()
    }
}

/// The lines of a section that can be used, each tried alone, so that one
/// mistake does not cost the others.
fn usable<T: DeserializeOwned>(
    section: &str,
    lines: &Table,
    ranges: impl Fn(&T) -> Vec<(&'static str, i64, i64, i64)>,
    findings: &mut Findings,
) -> Table {
    let mut good = Table::new();
    for (key, value) in lines {
        let line = Table::from_iter([(key.clone(), value.clone())]);
        let wrong = match line.clone().try_into::<T>() {
            Err(error) => Some(error.message().lines().next().unwrap_or("").to_owned()),
            Ok(read) => ranges(&read)
                .into_iter()
                .find(|(_, value, low, high)| !(low..=high).contains(&value))
                .map(|(_, value, low, high)| format!("must be from {low} to {high}, not {value}")),
        };
        match wrong {
            Some(why) => findings.warn(format!("map.toml: {section}.{key} is not used: {why}")),
            None => good.extend(line),
        }
    }
    good
}

impl Meta {
    pub fn protection(&self, findings: &mut Findings) -> Protection {
        let lines = usable("protection", &self.protection, Protection::ranges, findings);
        lines.try_into().unwrap_or_default()
    }

    /// The map's own lines for its generators.
    pub fn rates(&self, findings: &mut Findings) -> Table {
        usable("generators", &self.generators, Generators::ranges, findings)
    }
}

/// A mode by the name players know it by, or by its queue command.
pub fn mode(text: &str) -> Option<Mode> {
    let text = text.trim().to_ascii_lowercase();
    Mode::ALL.into_iter().find(|mode| {
        let short = ["solo", "doubles", "3v3v3v3", "4v4v4v4", "4v4"][mode.index()];
        text == short || text == mode.command()
    })
}

pub fn read(files: &Files) -> Result<Option<Meta>> {
    let Some(bytes) = files.read("map.toml")? else {
        return Ok(None);
    };
    let text = String::from_utf8(bytes).context("map.toml is not text")?;
    Ok(Some(toml::from_str(&text).context("map.toml is wrong")?))
}

/// A name made out of a folder's, such as "Sky Temple" for `sky_temple`.
pub fn title(folder: &str) -> String {
    let words = folder
        .split(['_', '-', ' '])
        .filter(|word| !word.is_empty());
    let capitalized = words.map(|word| {
        let mut letters = word.chars();
        let first = letters.next().map(|c| c.to_ascii_uppercase());
        first.into_iter().chain(letters).collect::<String>()
    });
    capitalized.collect::<Vec<_>>().join(" ")
}

/// Writes `map.toml` into a map's folder if there is none. A lobby has no modes
/// and no settings. The generators start with the speeds of `gameplay.toml`.
pub fn create(folder: &Path, name: &str, modes: &[Mode], rates: &Generators) -> Result<()> {
    let modes: Vec<_> = modes.iter().map(|mode| mode.command()).collect();
    let mut text = format!(
        "{HEADER}name = {:?}\nauthor = \"\"\nmodes = {modes:?}\n",
        title(name)
    );
    if !modes.is_empty() {
        let mut settings: DocumentMut = SETTINGS.parse()?;
        for (key, number, ..) in rates.ranges() {
            let line = &mut settings["generators"][key];
            // Setting the value alone would lose the comment above it.
            let decor = line.as_value().map(|old| old.decor().clone());
            *line = value(number);
            if let (Some(new), Some(decor)) = (line.as_value_mut(), decor) {
                *new.decor_mut() = decor;
            }
        }
        text.push_str(&settings.to_string());
    }
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(folder.join("map.toml"));
    match file {
        Ok(mut file) => Ok(std::io::Write::write_all(&mut file, text.as_bytes())?),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.into()),
    }
}
