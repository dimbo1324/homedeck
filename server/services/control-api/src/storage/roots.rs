//! Where the control API writes and reads backups, exports and the archive (docs/storage-parts.md):
//! writes go to the active part, reads cover every online part. The registry is read at every
//! call; one that cannot be read is an error, never "one part": a write that guessed would
//! land on the wrong disk.

use std::path::{Path, PathBuf};

use server_common::env::DataPaths;
use server_common::storage::{Kind, Storage, StorageError};

use crate::state::AppState;

pub(crate) fn load(paths: &DataPaths) -> Result<Storage, StorageError> {
    Storage::load(paths)
}

/// The folder new files of `kind` go to: the active part's.
pub(crate) fn write_dir(storage: &Storage, kind: Kind) -> PathBuf {
    storage.active_dir(kind)
}

/// The folders of `kind` in every online part, oldest first.
pub(crate) fn read_dirs(storage: &Storage, kind: Kind) -> Vec<(u32, PathBuf)> {
    storage.online_dirs(kind)
}

/// `paths` with the three kinds pointing at the active part, so code that takes `DataPaths`
/// measures and writes where the system writes now.
pub(crate) fn effective(paths: &DataPaths, storage: &Storage) -> DataPaths {
    DataPaths {
        archive: storage.active_dir(Kind::Archive),
        backups: storage.active_dir(Kind::Backups),
        exports: storage.active_dir(Kind::Exports),
        ..paths.clone()
    }
}

/// The folder backups of `sub` (`postgres`, `logs`) are written to.
pub(crate) async fn backup_write_root(
    state: &AppState,
    sub: &str,
) -> Result<PathBuf, StorageError> {
    let paths = state.env.paths.clone();
    let sub = sub.to_string();
    let storage = tokio::task::spawn_blocking(move || load(&paths))
        .await
        .map_err(|error| join_failure(&error))??;
    Ok(write_dir(&storage, Kind::Backups).join(sub))
}

/// The folders backups of `sub` are read from: every online part's, oldest first. A part that
/// is not attached has none to offer, and says nothing about what it holds.
pub(crate) async fn backup_read_roots(
    state: &AppState,
    sub: &str,
) -> Result<Vec<(u32, PathBuf)>, StorageError> {
    let paths = state.env.paths.clone();
    let sub = sub.to_string();
    let storage = tokio::task::spawn_blocking(move || load(&paths))
        .await
        .map_err(|error| join_failure(&error))??;
    Ok(read_dirs(&storage, Kind::Backups)
        .into_iter()
        .map(|(number, dir)| (number, dir.join(&sub)))
        .collect())
}

/// The folder digests are exported to.
pub(crate) async fn exports_write_dir(state: &AppState) -> Result<PathBuf, StorageError> {
    let paths = state.env.paths.clone();
    let storage = tokio::task::spawn_blocking(move || load(&paths))
        .await
        .map_err(|error| join_failure(&error))??;
    Ok(write_dir(&storage, Kind::Exports).join("digests"))
}

/// The folder the Obsidian notes go to (the active part's), and the same folder in every online
/// part, so a note an older part already holds is not written again.
pub(crate) async fn obsidian_dirs(
    state: &AppState,
) -> Result<(PathBuf, Vec<PathBuf>), StorageError> {
    let paths = state.env.paths.clone();
    let storage = tokio::task::spawn_blocking(move || load(&paths))
        .await
        .map_err(|error| join_failure(&error))??;
    let write = write_dir(&storage, Kind::Exports).join("obsidian");
    let read = read_dirs(&storage, Kind::Exports)
        .into_iter()
        .map(|(_, dir)| dir.join("obsidian"))
        .collect();
    Ok((write, read))
}

fn join_failure(error: &tokio::task::JoinError) -> StorageError {
    StorageError::BadRegistry(format!("a task failed: {error}"))
}

/// Finds the part and folder that hold backup `id` of `sub`, newest part first.
pub(crate) fn holder<'a>(roots: &'a [(u32, PathBuf)], id: &str) -> Option<&'a Path> {
    roots
        .iter()
        .rev()
        .map(|(_, root)| root.as_path())
        .find(|root| root.join(id).is_dir())
}

#[cfg(test)]
mod tests;
