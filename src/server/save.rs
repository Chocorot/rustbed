//! Writing files so that a crash or a full disk never leaves half of one.
//! Use `Saver` in systems: it writes on its own thread, off the tick.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::Serialize;
use valence::prelude::{bevy_ecs, Resource};

/// Replaces a file. Readers see the old contents or the new, never a mix.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_with(path, |file| file.write_all(bytes))
}

/// Fills a temporary file next to the target and renames it over the target
/// only when `fill` succeeds and the bytes are on disk.
fn write_atomic_with(
    path: &Path,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let folder = parent(path);
    fs::create_dir_all(folder)?;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    let number = COUNTER.fetch_add(1, Ordering::Relaxed);
    name.push(format!(".{}-{number}.tmp", std::process::id()));
    let temporary = folder.join(name);
    let written = File::create(&temporary)
        .and_then(|mut file| {
            fill(&mut file)?;
            file.sync_all()
        })
        .and_then(|()| replace(&temporary, path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written?;
    // The new name must reach the disk too. Windows cannot open a folder.
    #[cfg(unix)]
    let _ = File::open(folder).and_then(|folder| folder.sync_all());
    Ok(())
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

/// Renaming onto a file that exists replaces it, on Windows too. There a virus
/// scanner can hold the target for a moment, so try again.
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied && tries < 10 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

/// Reads a JSON file. A missing file is `None`. A broken one is moved aside, so
/// that the next save does not destroy it, and is `None` too. An error means
/// the file may still hold data: do not save over it.
pub fn load_json<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok(Some(value)),
        Err(error) => {
            let aside = aside(path);
            fs::rename(path, &aside)?;
            tracing::warn!(
                "{} is damaged ({error}). It was moved to {} and a new one is started.",
                path.display(),
                aside.display()
            );
            Ok(None)
        }
    }
}

/// A free name next to a damaged file.
fn aside(path: &Path) -> PathBuf {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let seconds = now.map_or(0, |since| since.as_secs());
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".damaged-{seconds}"));
    let mut free = parent(path).join(&name);
    let mut number = 1;
    while free.exists() {
        let mut next = name.clone();
        next.push(format!("-{number}"));
        free = parent(path).join(next);
        number += 1;
    }
    free
}

enum Job {
    Write(PathBuf, Vec<u8>),
    Append(PathBuf, Vec<u8>),
    Flush(Sender<()>),
}

/// Writes files on one thread, in the order in which they were asked for. The
/// server flushes it when it stops.
#[derive(Resource, Clone)]
pub struct Saver(Sender<Job>);

#[allow(dead_code)] // Some are for the modules that save profiles and records.
impl Saver {
    pub fn start() -> io::Result<Self> {
        let (sender, jobs) = mpsc::channel();
        std::thread::Builder::new()
            .name("saver".into())
            .spawn(move || work(jobs))?;
        Ok(Self(sender))
    }

    /// Replaces a file with these bytes.
    pub fn save(&self, path: PathBuf, bytes: Vec<u8>) {
        self.send(Job::Write(path, bytes));
    }

    /// Replaces a file with a value as JSON.
    pub fn save_json<T: Serialize>(&self, path: PathBuf, value: &T) {
        match serde_json::to_vec_pretty(value) {
            Ok(bytes) => self.save(path, bytes),
            Err(error) => tracing::error!("Could not save {}: {error}", path.display()),
        }
    }

    /// Adds a value to a file of one JSON value per line.
    pub fn append_json<T: Serialize>(&self, path: PathBuf, value: &T) {
        match serde_json::to_vec(value) {
            Ok(mut line) => {
                line.push(b'\n');
                self.send(Job::Append(path, line));
            }
            Err(error) => tracing::error!("Could not save {}: {error}", path.display()),
        }
    }

    /// Waits until everything asked for so far is written. Call it before
    /// reading a file that may just have been saved.
    pub fn flush(&self) {
        let (done, wait) = mpsc::channel();
        self.send(Job::Flush(done));
        let _ = wait.recv();
    }

    fn send(&self, job: Job) {
        if self.0.send(job).is_err() {
            tracing::error!("The thread that saves files has stopped; a save was lost.");
        }
    }
}

fn work(jobs: Receiver<Job>) {
    for job in jobs {
        let (path, result) = match job {
            Job::Write(path, bytes) => {
                let result = write_atomic(&path, &bytes);
                (path, result)
            }
            Job::Append(path, line) => {
                let result = append(&path, &line);
                (path, result)
            }
            Job::Flush(done) => {
                let _ = done.send(());
                continue;
            }
        };
        if let Err(error) = result {
            tracing::error!("Could not save {}: {error}", path.display());
        }
    }
}

fn append(path: &Path, line: &[u8]) -> io::Result<()> {
    fs::create_dir_all(parent(path))?;
    let mut file = OpenOptions::new().append(true).create(true).open(path)?;
    file.write_all(line)?;
    file.sync_data()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::tests::Scratch;

    #[test]
    fn a_write_that_fails_halfway_keeps_the_old_file() {
        let scratch = Scratch::new("halfway");
        let path = scratch.path().join("profile.json");
        write_atomic(&path, b"old").unwrap();
        let failed = write_atomic_with(&path, |file| {
            file.write_all(b"half of the ne")?;
            Err(io::Error::other("the disk is full"))
        });
        assert!(failed.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old");
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 1);
        write_atomic(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn a_damaged_file_is_moved_aside() {
        let scratch = Scratch::new("damaged");
        let path = scratch.path().join("bans.json");
        assert_eq!(load_json::<Vec<u32>>(&path).unwrap(), None);
        for broken in ["[1, 2", "nonsense"] {
            fs::write(&path, broken).unwrap();
            assert_eq!(load_json::<Vec<u32>>(&path).unwrap(), None);
            assert!(!path.exists());
        }
        // Both damaged files are still there.
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 2);
        write_atomic(&path, b"[3]").unwrap();
        assert_eq!(load_json::<Vec<u32>>(&path).unwrap(), Some(vec![3]));
    }

    #[test]
    fn saves_of_one_file_keep_their_order() {
        let scratch = Scratch::new("order");
        let path = scratch.path().join("data/players/one.json");
        let lines = scratch.path().join("data/matches/all.jsonl");
        let saver = Saver::start().unwrap();
        for number in 0..50 {
            saver.save_json(path.clone(), &number);
            saver.append_json(lines.clone(), &number);
        }
        saver.flush();
        assert_eq!(load_json::<u32>(&path).unwrap(), Some(49));
        let written = fs::read_to_string(lines).unwrap();
        let numbers: Vec<u32> = written.lines().map(|line| line.parse().unwrap()).collect();
        assert_eq!(numbers, (0..50).collect::<Vec<_>>());
    }
}
