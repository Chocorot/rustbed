//! The folder that holds everything a host owns, and its first start.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rustgate_sdk::link::folder::Folder;
use valence::prelude::{bevy_ecs, Resource};

use super::save;
use crate::config::{
    carry_over, settings_file, EFFECTS_FILE, GAMEPLAY_FILE, MENUS_FILE, MODES_FILE, REWARDS_FILE,
    SHOP_FILE, SOUNDS_FILE, TEXTS_FILE,
};

pub const SETTINGS_NAME: &str = "config.toml";
pub const GAMEPLAY_NAME: &str = "gameplay.toml";
pub const SHOP_NAME: &str = "shop.toml";
pub const MODES_NAME: &str = "modes.toml";
pub const MENUS_NAME: &str = "menus.toml";
pub const TEXTS_NAME: &str = "texts.toml";
pub const SOUNDS_NAME: &str = "sounds.toml";
pub const EFFECTS_NAME: &str = "effects.toml";
pub const REWARDS_NAME: &str = "rewards.toml";

/// The `fingerprint`s of default files that older versions wrote. One that is
/// still like that takes the new defaults. Add the last one of a file here when
/// its defaults change after a release.
const FORMER: [(&str, u64); 4] = [
    (TEXTS_NAME, 0xd1dd_c2d7_2f7e_9113),
    (TEXTS_NAME, 0xbfa5_af89_3eec_c39e),
    (TEXTS_NAME, 0xe056_e52b_6608_2170),
    (SOUNDS_NAME, 0xc9a4_888f_4248_ad41),
];

/// FNV-1a, which stays the same in every version.
pub fn fingerprint(text: &[u8]) -> u64 {
    text.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Whether the host has left a file as an older version wrote it.
fn untouched(name: &str, path: &Path) -> bool {
    fs::read(path).is_ok_and(|text| FORMER.contains(&(name, fingerprint(&text))))
}

/// The data folder. Always an absolute path.
#[derive(Resource, Clone, Debug)]
pub struct DataDir(PathBuf);

impl DataDir {
    pub fn new(root: PathBuf) -> Self {
        Self(root)
    }

    /// The chosen folder, or the one of the program.
    pub fn resolve(chosen: Option<PathBuf>) -> io::Result<Self> {
        Folder::resolve(chosen).map(|folder| Self(folder.root().to_owned()))
    }

    /// The same folder, as the loader uses it.
    pub fn folder(&self) -> Folder {
        Folder::new(self.0.clone())
    }

    pub fn root(&self) -> &Path {
        &self.0
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    pub fn maps(&self) -> PathBuf {
        self.0.join("maps")
    }

    pub fn data(&self) -> PathBuf {
        self.0.join("data")
    }

    /// One profile for each player.
    pub fn players(&self) -> PathBuf {
        self.data().join("players")
    }

    /// The records of finished matches.
    pub fn matches(&self) -> PathBuf {
        self.data().join("matches")
    }

    pub fn logs(&self) -> PathBuf {
        self.0.join("logs")
    }

    /// Makes what is missing and returns what it made. It never touches a file
    /// that exists, so a host's edits are kept, unless it is an old default. A server
    /// that runs `alone` has the settings of the loader in its files too.
    pub fn prepare(&self, alone: bool) -> Result<Vec<String>, String> {
        let folder = self.folder();
        let mut made = Vec::new();
        let mut folders = vec![self.maps(), self.players(), self.matches()];
        if alone {
            folders.push(self.logs());
        }
        folder.make(&folders, &mut made)?;
        if let Some((text, note)) = self.first_shop() {
            save::write_atomic(&self.file(SHOP_NAME), text.as_bytes())
                .map_err(|error| folder.refusal(&error))?;
            made.push(format!("{SHOP_NAME}{note}"));
        }
        for (name, text) in [
            (SETTINGS_NAME, settings_file(alone).as_str()),
            (GAMEPLAY_NAME, GAMEPLAY_FILE),
            (MODES_NAME, MODES_FILE),
            (MENUS_NAME, MENUS_FILE),
            (TEXTS_NAME, TEXTS_FILE),
            (SOUNDS_NAME, SOUNDS_FILE),
            (EFFECTS_NAME, EFFECTS_FILE),
            (REWARDS_NAME, REWARDS_FILE),
        ] {
            let path = self.file(name);
            if !path.exists() {
                save::write_atomic(&path, text.as_bytes())
                    .map_err(|error| folder.refusal(&error))?;
                made.push(name.to_owned());
            } else if untouched(name, &path) {
                save::write_atomic(&path, text.as_bytes())
                    .map_err(|error| folder.refusal(&error))?;
                made.push(format!(
                    "{name} (the new defaults; the old ones were unchanged)"
                ));
            }
        }
        Ok(made)
    }

    /// The shop for a folder without one, with the prices of an older version. A
    /// `gameplay.toml` with a mistake has to be corrected first, so that no
    /// price is lost.
    fn first_shop(&self) -> Option<(String, String)> {
        if self.file(SHOP_NAME).exists() {
            return None;
        }
        let gameplay = match fs::read_to_string(self.file(GAMEPLAY_NAME)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(_) => return None,
        };
        let gameplay = gameplay.strip_prefix('\u{feff}').unwrap_or(&gameplay);
        match carry_over(gameplay)? {
            (_, 0) => Some((SHOP_FILE.to_owned(), String::new())),
            (text, prices) => {
                let note = format!(" (with {prices} changed prices from {GAMEPLAY_NAME})");
                Some((text, note))
            }
        }
    }
}
