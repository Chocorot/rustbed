//! Finding and loading maps: the folders in `maps/`, and the included maps
//! that are packed in the program.

use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;

use anyhow::{bail, ensure, Context, Result};

use super::check::Findings;
use super::files::{self, Files};
use super::lobby::Lobby;
use super::markers::Kind;
use super::{build, lobby, markers, meta, places, schem, world};
use crate::config::Generators;
use crate::map::Map;

/// The most maps looked at in one folder.
const MAX_MAPS: usize = 128;

macro_rules! included {
    ($($name:literal),*) => {
        &[$(($name, include_bytes!(concat!("included/", $name, ".bundle")))),*]
    };
}

/// The lobby, packed by `tools/pack_lobby.py`, the maps that `tools/make_maps.py` makes, and those of
/// the Overcast Community, which `tools/convert_pgm.py` converts. The latter
/// carry their authors and license in `CREDITS.txt`.
pub const INCLUDED: &[(&str, &[u8])] = included!(
    "lobby",
    "amber_orchard",
    "dune_ruins",
    "frost_harbor",
    "glowcap_hollow",
    "sky_temple",
    "neon_district",
    "cinder_crater",
    "windmill_fields",
    "above_the_clouds",
    "arid",
    "ayutthaya",
    "bodiam_castle",
    "grand_enterprise",
    "imperium",
    "kaia",
    "karesansui",
    "riptide",
    "rizz",
    "sagojn",
    "savoy",
    "somnosphere",
    "spore",
    "undergrowth"
);

/// The `files::digest` of what earlier releases wrote for these maps. Add the
/// old one here when an included map changes, so that hosts who never touched
/// theirs get the new one.
const EARLIER: &[(&str, &str)] = &[
    ("lobby", "bf0f157f075be25c"),
    ("lobby", "07b4e22087ca6ef7"),
    ("lobby", "9f15edc59b04addc"),
    ("amber_orchard", "3e8a575af46e4257"),
    ("dune_ruins", "d04cb27f032d8e40"),
    ("frost_harbor", "d22fce006e6ef2f2"),
    ("glowcap_hollow", "a3eac7859a408bab"),
    ("sky_temple", "59713f243cc6bcfd"),
    ("neon_district", "7390c3f5c86afa7f"),
    ("amber_orchard", "0777064e3a6490dd"),
    ("dune_ruins", "28c06b6eedc5fca0"),
    ("frost_harbor", "713e71469639e09f"),
    ("glowcap_hollow", "b4432ce94c79cb6a"),
    ("sky_temple", "02cb3bfd994cab6b"),
    ("neon_district", "01339f6f647ae6f3"),
];

/// What came of loading one map.
pub struct Report {
    pub name: String,
    pub findings: Findings,
    /// What is wrong with its `places.toml`, which is not used then.
    pub misplaced: Vec<String>,
    pub map: Option<Arc<Map>>,
    pub lobby: Option<Lobby>,
}

impl Report {
    fn broken(name: &str, why: String) -> Self {
        let mut findings = Findings::default();
        findings.error(why);
        Self {
            name: name.into(),
            findings,
            misplaced: Vec::new(),
            map: None,
            lobby: None,
        }
    }

    pub fn loaded(&self) -> bool {
        self.map.is_some() || self.lobby.is_some()
    }

    /// The findings, a line each, under a line that sums them up.
    pub fn lines(&self) -> Vec<String> {
        let state = match (&self.map, &self.lobby) {
            (Some(map), _) => {
                let modes: Vec<_> = map.modes.iter().map(|mode| mode.name()).collect();
                let modes = match modes.as_slice() {
                    [] => "for no mode".to_owned(),
                    modes => modes.join(" and "),
                };
                format!("{} bases, {modes}", map.bases.len())
            }
            (_, Some(_)) => "lobby".into(),
            _ => "cannot be used".into(),
        };
        let count = self.findings.0.len();
        let mut lines = vec![format!("{}: {state}, {count} findings", self.name)];
        lines.extend(self.findings.0.iter().map(|finding| {
            let level = if finding.error { "ERROR" } else { "warning" };
            format!("  {level}: {}", finding.text)
        }));
        lines
    }
}

/// Whether a folder's name is safe to show and to type in a command.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c))
}

/// Reads a map out of its files. `schematic` names the file if it is one. A
/// `lobby` is one whatever is in it.
fn read(name: &str, files: &Files, schematic: Option<&str>, lobby: bool) -> Result<Report> {
    let meta = meta::read(files)?.unwrap_or_default();
    let mut source = match schematic {
        Some(file) => schem::read(&files.read(file)?.context("the file vanished")?)?,
        None => world::read(files)?,
    };
    let mut findings = Findings::default();
    for note in std::mem::take(&mut source.notes) {
        findings.warn(note);
    }
    for ((block, stand_in), count) in std::mem::take(&mut source.replaced) {
        findings.warn(format!(
            "{count} of {block}, which this server does not know, became {stand_in}"
        ));
    }
    let markers = markers::take(&mut source, &mut findings);
    let (own, misplaced) = match places::read(files) {
        Ok(own) => (own, Vec::new()),
        Err(mistakes) => (None, mistakes),
    };
    for mistake in &misplaced {
        findings.warn(format!("{mistake}. Nothing of the file is used"));
    }
    let arrives = own.as_ref().is_some_and(|own| own.spawn.is_some());
    let has = |kind| markers.iter().any(|marker| marker.kind == kind);
    // One that teams can play on stays a match map, unless it was chosen.
    let is_lobby = lobby || has(Kind::Lobby) || (arrives && !has(Kind::Spawn));
    let (map, lobby) = if is_lobby {
        (
            None,
            lobby::build(name, source, &markers, own, &mut findings),
        )
    } else {
        let mut map = build::build(name, source, &markers, &meta, &mut findings);
        if let Some(map) = &mut map {
            map.places = own.unwrap_or_default();
        }
        (map.map(Arc::new), None)
    };
    Ok(Report {
        name: name.into(),
        findings,
        misplaced,
        map,
        lobby,
    })
}

/// Loads a map, whatever is in it: a broken one is reported, never fatal.
pub fn load(name: &str, files: &Files, schematic: Option<&str>, lobby: bool) -> Report {
    // The files come from strangers. A mistake in reading them must not stop
    // the server.
    let result = catch_unwind(AssertUnwindSafe(|| read(name, files, schematic, lobby)));
    match result {
        Ok(Ok(report)) => report,
        Ok(Err(error)) => Report::broken(name, format!("{error:#}")),
        Err(_) => Report::broken(name, "the files could not be read".into()),
    }
}

/// The included map of a name, from the program itself.
pub fn included(name: &str, bundle: &[u8]) -> Report {
    match files::unbundle(bundle) {
        Ok(files) => load(name, &Files::Memory(files), None, false),
        Err(error) => Report::broken(name, format!("{error:#}")),
    }
}

/// Puts the included maps that are not there yet into the folder, so that
/// hosts can open and change them. Unchanged ones of an earlier release make
/// way for the new ones.
pub fn unpack_included(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder)?;
    for (name, bundle) in INCLUDED {
        let earlier = EARLIER.iter().filter(|(map, _)| map == name);
        let earlier: Vec<_> = earlier.map(|(_, digest)| *digest).collect();
        files::unpack(&files::unbundle(bundle)?, &folder.join(name), &earlier)
            .with_context(|| format!("cannot write the map {name}"))?;
    }
    Ok(())
}

/// Loads the map in one entry of the folder: a world, a folder with a
/// schematic, or a schematic. `rates` are for a `map.toml` that is missing, and
/// `lobby` is the name of the map that is the lobby.
pub fn load_entry(folder: &Path, entry: &str, rates: &Generators, lobby: &str) -> Result<Report> {
    let path = folder.join(entry);
    let meta = fs::symlink_metadata(&path).context("there is no such map")?;
    ensure!(!meta.is_symlink(), "it is a link, which is not followed");
    let name = entry.strip_suffix(".schem").unwrap_or(entry);
    ensure!(
        valid_name(name),
        "use only letters, digits, _ - and . in the name"
    );
    if meta.is_file() {
        ensure!(entry.ends_with(".schem"), "not a world folder or a .schem");
        let files = Files::Dir(folder.into());
        return Ok(load(name, &files, Some(entry), name == lobby));
    }
    let files = Files::Dir(path.clone());
    let schematic = if world::is_world(&files)? {
        None
    } else {
        let found = files.list("")?.into_iter().find(|f| f.ends_with(".schem"));
        match found {
            Some(file) => Some(file),
            None => bail!("no world (level.dat, region) and no .schem in the folder"),
        }
    };
    let report = load(name, &files, schematic.as_deref(), name == lobby);
    if report.loaded() {
        if let Err(error) = meta::create(&path, name, report.map.is_some(), rates) {
            tracing::warn!("Could not write map.toml for {name}: {error:#}");
        }
        let stands = match (&report.lobby, &report.map) {
            (Some(lobby), _) => lobby.places.clone(),
            (None, Some(map)) => map.places.clone(),
            (None, None) => Default::default(),
        };
        // One with a mistake exists, so it is not touched.
        if let Err(error) = places::create(&path, &stands) {
            tracing::warn!("Could not write places.toml for {name}: {error:#}");
        }
    }
    Ok(report)
}

/// The names of the entries of the folder that can be maps.
fn entries(folder: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let file = entry.file_type()?.is_file();
        let skip = name.starts_with('.')
            || name.ends_with(".unpacking")
            || (file && !name.ends_with(".schem"));
        if !skip {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// Loads every map in the folder.
pub fn load_folder(folder: &Path, rates: &Generators, lobby: &str) -> Result<Vec<Report>> {
    let names = entries(folder)?;
    if names.len() > MAX_MAPS {
        tracing::warn!("Only the first {MAX_MAPS} maps are loaded");
    }
    Ok(names
        .iter()
        .take(MAX_MAPS)
        .map(|entry| {
            load_entry(folder, entry, rates, lobby).unwrap_or_else(|error| {
                let name = entry.chars().filter(|c| !c.is_control()).take(48);
                Report::broken(&name.collect::<String>(), format!("{error:#}"))
            })
        })
        .collect())
}

/// The lobby among the loaded maps: the one of this name, or else the first.
pub fn report_of_lobby<'a>(reports: &'a [Report], name: &str) -> Option<&'a Report> {
    let mut lobbies = reports.iter().filter(|report| report.lobby.is_some());
    let named = lobbies.clone().find(|report| report.name == name);
    named.or_else(|| lobbies.next())
}

/// The entry of the folder that the map of this name is in.
pub fn entry_of(folder: &Path, name: &str) -> Option<String> {
    let entries = entries(folder).ok()?;
    entries
        .into_iter()
        .find(|entry| entry.strip_suffix(".schem").unwrap_or(entry) == name)
}
