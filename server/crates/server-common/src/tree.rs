//! Measuring a folder tree without following a link out of it.

use std::fs;
use std::io;
use std::path::Path;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TreeStats {
    pub files: u64,
    pub bytes: u64,
}

impl TreeStats {
    fn add(&mut self, other: TreeStats) {
        self.files = self.files.saturating_add(other.files);
        self.bytes = self.bytes.saturating_add(other.bytes);
    }
}

/// Files and bytes under `path`. A symbolic link counts as one file of no size and is never
/// entered; a missing `path` is an empty tree. Blocking.
pub fn tree_stats(path: &Path) -> io::Result<TreeStats> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(TreeStats::default()),
        Err(error) => return Err(error),
    };
    if metadata.file_type().is_symlink() {
        return Ok(TreeStats { files: 1, bytes: 0 });
    }
    if !metadata.is_dir() {
        return Ok(TreeStats {
            files: 1,
            bytes: metadata.len(),
        });
    }
    let mut total = TreeStats::default();
    for entry in fs::read_dir(path)? {
        match tree_stats(&entry?.path()) {
            Ok(stats) => total.add(stats),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests;
