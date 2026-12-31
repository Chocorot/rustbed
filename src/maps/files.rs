//! Where a map's files come from: a folder on disk, or the bundle of an
//! included map that is packed in the program.
//!
//! Maps come from strangers, so nothing is followed out of the folder and
//! nothing is read without a limit.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use flate2::read::{GzDecoder, ZlibDecoder};
use sha2::{Digest, Sha256};
use valence::nbt::binary::from_binary;
use valence::nbt::Compound;

use super::places;

/// The largest file read from a map.
pub const MAX_FILE: u64 = 64 << 20;
/// The largest NBT data that one compressed chunk or file may unpack to.
pub const MAX_NBT: u64 = 32 << 20;
/// The most files a bundle may hold.
const MAX_BUNDLED: usize = 256;

pub enum Files {
    Dir(PathBuf),
    /// Paths with `/`, relative to the map's folder.
    Memory(BTreeMap<String, Vec<u8>>),
}

impl Files {
    /// The bytes of a file, or `None` if there is no such file.
    pub fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Memory(files) => Ok(files.get(path).cloned()),
            Self::Dir(root) => {
                let Some(full) = plain_path(root, path)? else {
                    return Ok(None);
                };
                ensure!(full.is_file(), "{path} is not a file");
                let mut bytes = Vec::new();
                fs::File::open(&full)
                    .and_then(|file| file.take(MAX_FILE + 1).read_to_end(&mut bytes))
                    .with_context(|| format!("cannot read {path}"))?;
                ensure!(bytes.len() as u64 <= MAX_FILE, "{path} is too large");
                Ok(Some(bytes))
            }
        }
    }

    /// The names of the files in a folder, sorted. Links are left out.
    pub fn list(&self, folder: &str) -> Result<Vec<String>> {
        let mut names = match self {
            Self::Memory(files) => files
                .keys()
                .filter_map(|path| match folder {
                    "" => Some(path.as_str()),
                    _ => path.strip_prefix(folder)?.strip_prefix('/'),
                })
                .filter(|name| !name.contains('/'))
                .map(str::to_owned)
                .collect(),
            Self::Dir(root) => {
                let full = if folder.is_empty() {
                    Some(root.clone())
                } else {
                    plain_path(root, folder)?
                };
                let Some(full) = full else {
                    return Ok(Vec::new());
                };
                let mut names = Vec::new();
                for entry in fs::read_dir(full)?.take(10_000) {
                    let entry = entry?;
                    if entry.file_type()?.is_file() {
                        names.extend(entry.file_name().into_string().ok());
                    }
                }
                names
            }
        };
        names.sort();
        Ok(names)
    }
}

/// `root` joined with `path`, if it exists. Refuses links and anything that
/// would leave the folder.
fn plain_path(root: &Path, path: &str) -> Result<Option<PathBuf>> {
    let mut full = root.to_owned();
    for part in Path::new(path).components() {
        let Component::Normal(part) = part else {
            bail!("unsafe path {path:?}");
        };
        full.push(part);
        match fs::symlink_metadata(&full) {
            Ok(meta) => ensure!(!meta.is_symlink(), "{path} is a link"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).context(format!("cannot read {path}")),
        }
    }
    Ok(Some(full))
}

/// How a piece of NBT data is compressed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    Gzip,
    Zlib,
    Plain,
}

/// Unpacks and reads NBT data, refusing data that grows past the limit.
pub fn nbt(data: &[u8], packing: Packing) -> Result<Compound> {
    let mut plain = Vec::new();
    match packing {
        Packing::Gzip => GzDecoder::new(data)
            .take(MAX_NBT + 1)
            .read_to_end(&mut plain)?,
        Packing::Zlib => ZlibDecoder::new(data)
            .take(MAX_NBT + 1)
            .read_to_end(&mut plain)?,
        Packing::Plain => data.take(MAX_NBT + 1).read_to_end(&mut plain)?,
    };
    ensure!(plain.len() as u64 <= MAX_NBT, "data unpacks to too much");
    let (compound, _) = from_binary::<String>(&mut plain.as_slice())?;
    Ok(compound)
}

/// A file that is NBT, gzipped as Minecraft writes `level.dat`, or not.
pub fn nbt_file(data: &[u8]) -> Result<Compound> {
    let packing = if data.starts_with(&[0x1f, 0x8b]) {
        Packing::Gzip
    } else {
        Packing::Plain
    };
    nbt(data, packing)
}

/// The files of a bundle: gzipped entries of a name and its bytes, each with
/// its length before it.
pub fn unbundle(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut plain = Vec::new();
    GzDecoder::new(data)
        .take(MAX_FILE + 1)
        .read_to_end(&mut plain)?;
    ensure!(plain.len() as u64 <= MAX_FILE, "the bundle is too large");
    let mut rest = plain.as_slice();
    let mut files = BTreeMap::new();
    let take = |rest: &mut &[u8], length: usize| -> Result<Vec<u8>> {
        ensure!(length <= rest.len(), "the bundle ends early");
        let (head, tail) = rest.split_at(length);
        *rest = tail;
        Ok(head.to_vec())
    };
    while !rest.is_empty() {
        let length = take(&mut rest, 2)?;
        let length = u16::from_be_bytes([length[0], length[1]]);
        let name = String::from_utf8(take(&mut rest, length.into())?)?;
        ensure!(
            Path::new(&name)
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
            "unsafe path {name:?} in the bundle"
        );
        let length = take(&mut rest, 4)?;
        let length = u32::from_be_bytes(length.try_into().expect("four bytes"));
        let bytes = take(&mut rest, length as usize)?;
        files.insert(name, bytes);
        ensure!(files.len() <= MAX_BUNDLED, "too many files in the bundle");
    }
    Ok(files)
}

/// The opposite of `unbundle`.
#[cfg(test)]
pub fn bundle(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    use std::io::Write;
    let level = flate2::Compression::default();
    let mut out = flate2::write::GzEncoder::new(Vec::new(), level);
    for (name, bytes) in files {
        let mut write = |data: &[u8]| out.write_all(data).expect("writing to memory");
        write(&(name.len() as u16).to_be_bytes());
        write(name.as_bytes());
        write(&(bytes.len() as u32).to_be_bytes());
        write(bytes);
    }
    out.finish().expect("writing to memory")
}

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
                crate::server::save::write_atomic(&path, new)?;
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
