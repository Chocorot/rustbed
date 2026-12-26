//! The folder that holds everything a host owns, and its first start.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use valence::prelude::{bevy_ecs, Resource};

use super::save;
use crate::config::{GAMEPLAY_FILE, SETTINGS_FILE};

pub const SETTINGS_NAME: &str = "config.toml";
pub const GAMEPLAY_NAME: &str = "gameplay.toml";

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

    pub fn logs(&self) -> PathBuf {
        self.0.join("logs")
    }

    /// Makes what is missing and returns what it made. It never touches a file
    /// that exists, so a host's edits are kept.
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
        for (name, text) in [
            (SETTINGS_NAME, SETTINGS_FILE),
            (GAMEPLAY_NAME, GAMEPLAY_FILE),
        ] {
            let path = self.file(name);
            if !path.exists() {
                save::write_atomic(&path, text.as_bytes()).map_err(|error| self.refusal(&error))?;
                made.push(name.to_owned());
            }
        }
        Ok(made)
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
