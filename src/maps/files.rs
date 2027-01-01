//! The folders of maps: reading them safely, telling them apart, and unpacking
//! those that come with the program.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::Result;
use sha2::{Digest, Sha256};

use super::places;
use crate::server::save::write_atomic;

pub use rustgate_sdk::worlds::files::*;

/// Tells files apart by their names and all that is in them. A `places.toml` that
/// nobody changed does not count: Rustbed adds one to a map that has none.
pub fn digest(files: &BTreeMap<String, Vec<u8>>) -> String {
    let mut hash = Sha256::new();
    let added = |name: &str, bytes: &[u8]| {
        name == places::NAME && std::str::from_utf8(bytes).is_ok_and(places::untouched)
    };
    for (name, bytes) in files.iter().filter(|(name, bytes)| !added(name, bytes)) {
        for part in [name.as_bytes(), bytes] {
            hash.update((part.len() as u32).to_be_bytes());
            hash.update(part);
        }
    }
    let hash = hash.finalize();
    hash[..8].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The digest of a folder that holds only files of these names.
fn digest_of(folder: &Path, names: &BTreeMap<String, Vec<u8>>) -> Option<String> {
    let mut files = BTreeMap::new();
    let mut open = vec![folder.to_owned()];
    while let Some(place) = open.pop() {
        for entry in fs::read_dir(&place).ok()? {
            let entry = entry.ok()?;
            let kind = entry.file_type().ok()?;
            if kind.is_dir() {
                open.push(entry.path());
                continue;
            }
            let path = entry.path();
            let inside = path.strip_prefix(folder).ok()?;
            let parts = inside.iter().map(|part| part.to_str());
            let name = parts.collect::<Option<Vec<_>>>()?.join("/");
            // Something of the host's. This also ends the search in time.
            let known = names.contains_key(&name) || name == places::NAME;
            if !kind.is_file() || !known {
                return None;
            }
            files.insert(name, fs::read(path).ok()?);
        }
    }
    Some(digest(&files))
}

/// Writes the files of a map into a new folder. Leaves an existing one alone,
/// unless it is still just as an earlier release wrote it: one of `earlier`. One
/// that differs only in a `places.toml` that nobody changed gets the new one.
pub fn unpack(files: &BTreeMap<String, Vec<u8>>, folder: &Path, earlier: &[&str]) -> Result<()> {
    if let Ok(found) = fs::symlink_metadata(folder) {
        let places = files.get(places::NAME);
        let known = found.is_dir() && (!earlier.is_empty() || places.is_some());
        let there = known.then(|| digest_of(folder, files)).flatten();
        if let Some(new) = places.filter(|_| there.as_ref() == Some(&digest(files))) {
            let path = folder.join(places::NAME);
            if fs::read(&path).ok().as_ref() != Some(new) {
                write_atomic(&path, new)?;
            }
            return Ok(());
        }
        if !there.is_some_and(|digest| earlier.contains(&digest.as_str())) {
            return Ok(());
        }
    }
    // Filled beside the target first, so that a stop halfway leaves no half map.
    let half = folder.with_extension("unpacking");
    if half.exists() {
        fs::remove_dir_all(&half)?;
    }
    for (name, bytes) in files {
        let path = half.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, bytes)?;
    }
    if folder.exists() {
        fs::remove_dir_all(folder)?;
    }
    fs::rename(&half, folder)?;
    Ok(())
}
