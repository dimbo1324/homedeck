//! Walking a pack folder, and the checksum file that covers it.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use homedeck_chats::fileio::IO_BLOCK_BYTES;
use sha2::{Digest, Sha256};

use super::{CHECKSUMS_FILE, PacksError, Result};

/// A pack is a handful of folders; anything deeper is not one.
const MAX_DEPTH: usize = 6;
const SHA256_HEX_CHARS: usize = 64;
const MAX_FILES: usize = 200_000;
const MAX_CHECKSUMS_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
pub(super) struct PackFile {
    /// Relative to the pack, `/`-separated.
    pub rel: String,
    pub path: PathBuf,
}

/// Every file under `dir`, by name. A link, or anything that is neither a file nor a folder,
/// is [`PacksError::Unsafe`]: it is looked at without being followed.
pub(super) fn list_files(dir: &Path) -> Result<Vec<PackFile>> {
    let mut found = Vec::new();
    walk(dir, "", 0, &mut found)?;
    found.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(found)
}

fn walk(dir: &Path, prefix: &str, depth: usize, found: &mut Vec<PackFile>) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(PacksError::Unsafe("folders nested too deeply".to_string()));
    }
    let entries = fs::read_dir(dir).map_err(|source| PacksError::io("list", dir, source))?;
    for entry in entries {
        let entry = entry.map_err(|source| PacksError::io("list", dir, source))?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| PacksError::Unsafe("a name that is not text".to_string()))?;
        let rel = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let kind = entry
            .file_type()
            .map_err(|source| PacksError::io("inspect", &entry.path(), source))?;
        if kind.is_symlink() {
            return Err(PacksError::Unsafe(format!("{rel} is a link")));
        }
        if kind.is_dir() {
            walk(&entry.path(), &rel, depth + 1, found)?;
        } else if kind.is_file() {
            if found.len() >= MAX_FILES {
                return Err(PacksError::Unsafe("too many files".to_string()));
            }
            found.push(PackFile {
                rel,
                path: entry.path(),
            });
        } else {
            return Err(PacksError::Unsafe(format!("{rel} is not a plain file")));
        }
    }
    Ok(())
}

pub(super) fn sha256_of(path: &Path) -> Result<String> {
    let mut file = File::open(path).map_err(|source| PacksError::io("read", path, source))?;
    let mut hasher = Sha256::new();
    let mut block = vec![0_u8; IO_BLOCK_BYTES];
    loop {
        let read = file
            .read(&mut block)
            .map_err(|source| PacksError::io("read", path, source))?;
        if read == 0 {
            break;
        }
        hasher.update(&block[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Writes `checksums.sha256` for every file of `dir` but itself.
pub(super) fn write_checksums(dir: &Path) -> Result<()> {
    let mut text = String::new();
    for file in list_files(dir)?
        .iter()
        .filter(|file| file.rel != CHECKSUMS_FILE)
    {
        text.push_str(&format!("{}  {}\n", sha256_of(&file.path)?, file.rel));
    }
    let path = dir.join(CHECKSUMS_FILE);
    homedeck_chats::fileio::atomic_write(&path, text.as_bytes())?;
    Ok(())
}

/// `relative path -> hash` from `checksums.sha256`. A path that is absolute, climbs out or
/// uses a backslash is refused instead of being compared.
pub(super) fn read_checksums(dir: &Path) -> Result<BTreeMap<String, String>> {
    let path = dir.join(CHECKSUMS_FILE);
    let mut text = String::new();
    File::open(&path)
        .map_err(|source| PacksError::io("read", &path, source))?
        .take(MAX_CHECKSUMS_BYTES)
        .read_to_string(&mut text)
        .map_err(|source| PacksError::io("read", &path, source))?;
    let mut listed = BTreeMap::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let (hash, rel) = line.split_once("  ").ok_or_else(|| {
            PacksError::Unsafe("a malformed line in checksums.sha256".to_string())
        })?;
        let clean_path = !rel.is_empty()
            && !rel.starts_with('/')
            && !rel.contains('\\')
            && rel
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..");
        let clean_hash =
            hash.len() == SHA256_HEX_CHARS && hash.bytes().all(|b| b.is_ascii_hexdigit());
        if !clean_path || !clean_hash {
            return Err(PacksError::Unsafe(
                "a malformed line in checksums.sha256".to_string(),
            ));
        }
        listed.insert(rel.to_string(), hash.to_ascii_lowercase());
    }
    Ok(listed)
}
