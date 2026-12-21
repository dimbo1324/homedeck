//! The folders a cleanup empties: the backup sets, the log archives, the exports. The folder
//! itself stays, so the next backup or export finds it. Nothing is ever followed through a
//! link: an entry that is a link is removed as the link, not entered.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use server_common::tree::{TreeStats, tree_stats};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) items: u64,
    pub(crate) bytes: u64,
}

/// Entries directly under `root` and the bytes below them. A missing `root` is empty.
pub(crate) fn measure(root: &Path) -> io::Result<Counts> {
    let mut counts = Counts::default();
    for entry in entries(root)? {
        let TreeStats { bytes, .. } = tree_stats(&entry)?;
        counts.items += 1;
        counts.bytes = counts.bytes.saturating_add(bytes);
    }
    Ok(counts)
}

/// Removes every entry under `root`, keeping `root`; returns what was removed. An entry that
/// cannot be removed stops the run with its error (kind only), after the ones before it.
pub(crate) fn empty(root: &Path) -> io::Result<Counts> {
    let mut removed = Counts::default();
    for entry in entries(root)? {
        let stats = tree_stats(&entry).unwrap_or_default();
        remove_entry(&entry)?;
        removed.items += 1;
        removed.bytes = removed.bytes.saturating_add(stats.bytes);
    }
    Ok(removed)
}

fn entries(root: &Path) -> io::Result<Vec<PathBuf>> {
    let listing = match fs::read_dir(root) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut found = Vec::new();
    for entry in listing {
        found.push(entry?.path());
    }
    found.sort();
    Ok(found)
}

fn remove_entry(path: &Path) -> io::Result<()> {
    let removed = if fs::symlink_metadata(path)?.file_type().is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match removed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests;
