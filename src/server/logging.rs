//! Logs go to the console and to `logs/`: `latest.log`, and the older ones by
//! date. The files are plain text and only so many are kept.

use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter};

const LATEST: &str = "latest.log";
/// Old files kept besides the latest.
const KEPT: usize = 10;
/// A file is closed when a day ends or it grows past this.
const MAX_BYTES: u64 = 10 * 1024 * 1024;

/// The open log, so that a restart can let go of it.
static LOG: OnceLock<Arc<Mutex<Rotating>>> = OnceLock::new();

/// Closes the log file: Windows cannot rename one that is open, which is what
/// the next server does with it. What is logged later goes to the console only.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn close() -> io::Result<()> {
    if let Some(log) = LOG.get() {
        let nothing = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let mut log = log.lock().unwrap();
        log.file = OpenOptions::new().write(true).open(nothing)?;
        log.closed = true;
    }
    Ok(())
}

/// Starts logging for the whole program. `RUST_LOG` filters as usual.
pub fn init(folder: &Path) -> io::Result<()> {
    let file = Arc::new(Mutex::new(Rotating::open(folder, MAX_BYTES)?));
    let _ = LOG.set(file.clone());
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // The file layer comes first, so that no colour codes reach it.
    let file = fmt::layer()
        .with_ansi(false)
        .with_writer(move || Shared(file.clone()));
    let console = fmt::layer()
        .with_ansi(io::stderr().is_terminal() && !cfg!(windows))
        .with_writer(io::stderr);
    tracing_subscriber::registry()
        .with(filter)
        .with(file)
        .with(console)
        .try_init()
        .map_err(io::Error::other)?;
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        tracing::error!("Rustbed crashed: {panic}");
        print(panic);
    }));
    Ok(())
}

/// The log file as every thread writes to it.
struct Shared(Arc<Mutex<Rotating>>);

impl Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.lock().unwrap().flush()
    }
}

struct Rotating {
    folder: PathBuf,
    file: File,
    day: String,
    size: u64,
    limit: u64,
    /// Handed over to the next server, so it is not renamed any more.
    closed: bool,
}

impl Rotating {
    /// Puts the last run's log away and starts a new one.
    fn open(folder: &Path, limit: u64) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let latest = folder.join(LATEST);
        if let Ok(old) = fs::metadata(&latest) {
            if old.len() > 0 {
                let written = old.modified().unwrap_or_else(|_| SystemTime::now());
                put_away(folder, &day(written))?;
            }
        }
        Ok(Self {
            folder: folder.to_owned(),
            file: create(&latest)?,
            day: day(SystemTime::now()),
            size: 0,
            limit,
            closed: false,
        })
    }

    fn rotate(&mut self, today: String) -> io::Result<()> {
        // Windows cannot rename a file that is open.
        self.file = create(&self.folder.join(".closing.log"))?;
        put_away(&self.folder, &self.day)?;
        self.file = create(&self.folder.join(LATEST))?;
        let _ = fs::remove_file(self.folder.join(".closing.log"));
        self.day = today;
        self.size = 0;
        Ok(())
    }
}

fn create(path: &Path) -> io::Result<File> {
    OpenOptions::new().append(true).create(true).open(path)
}

impl Write for Rotating {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let today = day(SystemTime::now());
        if !self.closed && self.size > 0 && (today != self.day || self.size >= self.limit) {
            // Logging goes on in the old file when this fails.
            let _ = self.rotate(today);
        }
        self.size += bytes.len() as u64;
        self.file.write_all(bytes)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Renames the latest log after its day and drops the oldest files.
fn put_away(folder: &Path, day: &str) -> io::Result<()> {
    let number = dated(folder)?
        .iter()
        .filter_map(|name| name.strip_prefix(day)?.strip_prefix('-'))
        .filter_map(|rest| rest.strip_suffix(".log")?.parse::<u32>().ok())
        .max()
        .map_or(1, |last| last + 1);
    let name = format!("{day}-{number:04}.log");
    fs::rename(folder.join(LATEST), folder.join(name))?;
    let old = dated(folder)?;
    for name in old.iter().take(old.len().saturating_sub(KEPT)) {
        fs::remove_file(folder.join(name))?;
    }
    Ok(())
}

/// The dated logs, oldest first.
fn dated(folder: &Path) -> io::Result<Vec<String>> {
    let mut names: Vec<_> = fs::read_dir(folder)?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("20") && name.ends_with(".log"))
        .collect();
    names.sort();
    Ok(names)
}

/// The date in UTC, as `2026-01-31`.
fn day(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let (year, month, day) = civil((since.as_secs() / 86_400) as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The calendar date of a count of days since 1970 (Howard Hinnant's
/// `civil_from_days`), which saves a date library.
fn civil(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::tests::Scratch;

    #[test]
    fn old_logs_are_dated_and_only_some_are_kept() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_782), (2024, 2, 29));
        let scratch = Scratch::new("logs");
        let folder = scratch.path();
        for _ in 0..3 {
            let mut log = Rotating::open(folder, 8).unwrap();
            for _ in 0..8 {
                log.write_all(b"a line\nand more\n").unwrap();
            }
        }
        assert_eq!(dated(folder).unwrap().len(), KEPT);
        assert!(folder.join(LATEST).is_file());
        assert_eq!(fs::read_dir(folder).unwrap().count(), KEPT + 1);
    }
}
