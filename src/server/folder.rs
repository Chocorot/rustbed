//! The folder that holds everything a host owns, and its first start.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use valence::prelude::{bevy_ecs, Resource};

use super::save;
use crate::config::{
    carry_over, EFFECTS_FILE, GAMEPLAY_FILE, MENUS_FILE, MODES_FILE, REWARDS_FILE, SETTINGS_FILE,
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
    #[cfg(test)]
    pub fn new(root: PathBuf) -> Self {
        Self(root)
    }

    /// The chosen folder, or the one of the program. A double-clicked program
    /// may start in any folder, so the current one says nothing.
    pub fn resolve(chosen: Option<PathBuf>) -> io::Result<Self> {
        let root = match chosen {
            Some(folder) => std::path::absolute(folder)?,
            None => program_folder()?,
        };
        Ok(Self(root))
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

    /// Who is whose friend.
    pub fn friends(&self) -> PathBuf {
        self.data().join("friends.json")
    }

    /// What the bots have learned.
    pub fn trained_hands(&self) -> PathBuf {
        self.data().join("bots").join("hands.bin")
    }

    /// The network that chooses their goals.
    pub fn trained_head(&self) -> PathBuf {
        self.data().join("bots").join("head.bin")
    }

    pub fn logs(&self) -> PathBuf {
        self.0.join("logs")
    }

    /// Makes what is missing and returns what it made. It never touches a file
    /// that exists, so a host's edits are kept, unless it is an old default.
    pub fn prepare(&self) -> Result<Vec<String>, String> {
        self.check_writable()
            .map_err(|error| self.refusal(&error))?;
        let mut made = Vec::new();
        for folder in [self.maps(), self.players(), self.matches(), self.logs()] {
            if !folder.is_dir() {
                fs::create_dir_all(&folder).map_err(|error| self.refusal(&error))?;
                let name = folder.strip_prefix(&self.0).unwrap_or(&folder);
                made.push(format!("{}/", name.display()));
            }
        }
        if let Some((text, note)) = self.first_shop() {
            save::write_atomic(&self.file(SHOP_NAME), text.as_bytes())
                .map_err(|error| self.refusal(&error))?;
            made.push(format!("{SHOP_NAME}{note}"));
        }
        for (name, text) in [
            (SETTINGS_NAME, SETTINGS_FILE),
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
                save::write_atomic(&path, text.as_bytes()).map_err(|error| self.refusal(&error))?;
                made.push(name.to_owned());
            } else if untouched(name, &path) {
                save::write_atomic(&path, text.as_bytes()).map_err(|error| self.refusal(&error))?;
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

    /// Keeps a second server out of the folder, where it would overwrite what
    /// this one saves. The folder is free again when the file is closed.
    pub fn lock(&self) -> Result<File, String> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.file(".lock"))
            .map_err(|error| self.refusal(&error))?;
        match file.try_lock() {
            Err(TryLockError::WouldBlock) => Err(format!(
                "A Rustbed server is already running with the folder {}. Stop it first, or \
                 pick another folder with --dir <folder>.",
                self.0.display()
            )),
            // Some network drives cannot lock. Running matters more there.
            Ok(()) | Err(TryLockError::Error(_)) => Ok(file),
        }
    }

    fn check_writable(&self) -> io::Result<()> {
        fs::create_dir_all(&self.0)?;
        let probe = self.0.join(format!(".write-test-{}", std::process::id()));
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)?;
        fs::remove_file(probe)
    }

    fn refusal(&self, error: &io::Error) -> String {
        format!(
            "Cannot write to the folder {}: {error}. Move the program to a folder you own, \
             or pick another one with --dir <folder>.",
            self.0.display()
        )
    }
}

fn program_folder() -> io::Result<PathBuf> {
    let program = std::env::current_exe()?;
    // A link to the program means the program it points at. Windows would
    // answer with a `\\?\` path, so it is left alone there.
    #[cfg(unix)]
    let program = fs::canonicalize(program)?;
    program
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| io::Error::other("the program has no folder"))
}
