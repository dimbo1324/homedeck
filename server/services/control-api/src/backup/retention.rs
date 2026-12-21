//! The backup folders: their names, listing them, forgetting the oldest, and clearing what a
//! crash left half-written.

use std::path::{Path, PathBuf};

use jiff::Timestamp;

use super::error::BackupError;
use super::manifest::{self, Manifest, STAMP_FORMAT};

pub(crate) const PARTIAL_SUFFIX: &str = ".partial";

/// `2026-12-21T03-00-00Z`: exactly this shape, so an id from outside can never be a path.
pub(crate) fn is_stamp(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 20
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            10 => *byte == b'T',
            13 | 16 => *byte == b'-',
            19 => *byte == b'Z',
            _ => byte.is_ascii_digit(),
        })
}

pub(crate) fn stamp(at: Timestamp) -> String {
    at.strftime(STAMP_FORMAT).to_string()
}

/// A stamp no folder in `root` uses yet, counting forward by seconds.
pub(crate) fn fresh_stamp(root: &Path, mut at: Timestamp) -> String {
    loop {
        let candidate = stamp(at);
        if !root.join(&candidate).exists()
            && !root.join(format!("{candidate}{PARTIAL_SUFFIX}")).exists()
        {
            return candidate;
        }
        at = at
            .checked_add(jiff::SignedDuration::from_secs(1))
            .unwrap_or(at);
    }
}

/// The finished backups of a kind, the newest first.
pub(crate) async fn finished(root: &Path) -> Result<Vec<String>, BackupError> {
    let mut names = Vec::new();
    let mut entries = match tokio::fs::read_dir(root).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(names),
        Err(error) => return Err(error.into()),
    };
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_stamp(&name) && entry.file_type().await?.is_dir() {
            names.push(name);
        }
    }
    names.sort_unstable_by(|a, b| b.cmp(a));
    Ok(names)
}

pub(crate) async fn read_manifest(root: &Path, id: &str) -> Result<Manifest, BackupError> {
    if !is_stamp(id) {
        return Err(BackupError::BadId);
    }
    match manifest::read(&root.join(id)).await {
        Ok(manifest) => Ok(manifest),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(BackupError::NotFound),
        Err(error) => Err(error.into()),
    }
}

/// Deletes all but the newest `keep` backups (0 keeps all) and returns how many remain.
pub(crate) async fn prune(root: &Path, keep: usize) -> Result<usize, BackupError> {
    let names = finished(root).await?;
    if keep == 0 {
        return Ok(names.len());
    }
    for stale in names.iter().skip(keep) {
        if let Err(error) = tokio::fs::remove_dir_all(root.join(stale)).await {
            tracing::warn!(%error, backup = %stale, "could not delete an old backup");
        }
    }
    Ok(names.len().min(keep))
}

/// Like [`prune`] over several parts' folders of one kind: the newest `keep` backups of all of
/// them together stay, whichever part holds them, and the older ones are deleted from the part
/// that holds them. Returns how many remain.
pub(crate) async fn prune_across(
    roots: &[(u32, PathBuf)],
    keep: usize,
) -> Result<usize, BackupError> {
    let mut all: Vec<(String, &Path)> = Vec::new();
    for (_, root) in roots {
        for id in finished(root).await? {
            all.push((id, root.as_path()));
        }
    }
    all.sort_unstable_by(|a, b| b.0.cmp(&a.0));
    if keep == 0 {
        return Ok(all.len());
    }
    for (stale, root) in all.iter().skip(keep) {
        if let Err(error) = tokio::fs::remove_dir_all(root.join(stale)).await {
            tracing::warn!(%error, backup = %stale, "could not delete an old backup");
        }
    }
    Ok(all.len().min(keep))
}

/// Removes the folders and files a crashed backup left behind.
pub(crate) async fn clear_partial(root: &Path) -> Result<(), BackupError> {
    let mut entries = match tokio::fs::read_dir(root).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(PARTIAL_SUFFIX) {
            continue;
        }
        let path = entry.path();
        let removed = if entry.file_type().await?.is_dir() {
            tokio::fs::remove_dir_all(&path).await
        } else {
            tokio::fs::remove_file(&path).await
        };
        if let Err(error) = removed {
            tracing::warn!(%error, "could not remove an unfinished backup");
        }
    }
    Ok(())
}

/// Removes a half-written backup folder when dropped, unless [`Self::keep`] was called: an
/// error, a panic or a cancelled request leaves no half set behind.
pub(crate) struct PartialGuard {
    path: Option<PathBuf>,
}

impl PartialGuard {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    pub(crate) fn keep(mut self) {
        self.path = None;
    }
}

impl Drop for PartialGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            if let Err(error) = std::fs::remove_dir_all(&path) {
                tracing::warn!(%error, "could not remove an unfinished backup");
            }
        }
    }
}

#[cfg(test)]
mod tests;
