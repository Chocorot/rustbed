//! `map.toml`, beside a map: what players call it, who made it and which modes
//! are played on it. It is written once if it is missing.

use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::files::Files;
use crate::arena::Mode;

const HEADER: &str = "# About this map. Delete the file to have it written again.\n\
                      # modes: solo, doubles, 3v3v3v3, 4v4v4v4, 4v4. Empty means every\n\
                      # mode that fits the number of bases.\n";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub name: String,
    pub author: String,
    pub modes: Vec<String>,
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

/// Writes `map.toml` into a map's folder if there is none.
pub fn create(folder: &Path, name: &str, modes: &[Mode]) -> Result<()> {
    let meta = Meta {
        name: title(name),
        author: String::new(),
        modes: modes.iter().map(|mode| mode.command().into()).collect(),
    };
    let text = format!("{HEADER}{}", toml::to_string(&meta)?);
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
