//! What takes the space: the sizes of the archive, the backups and the exports, and the
//! database's. Walking a large archive is slow, so this runs once a day (and its result is
//! kept as the day's samples), never on every check.

use std::path::Path;

use server_common::env::DataPaths;
use server_common::storage::Kind;
use tokio_util::sync::CancellationToken;

use crate::reports::store::SampleRow;
use crate::storage::roots;

pub(crate) const ARCHIVE: &str = "size:archive";
pub(crate) const BACKUPS: &str = "size:backups";
pub(crate) const EXPORTS: &str = "size:exports";
pub(crate) const DATABASE: &str = "size:database";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Sizes {
    pub(crate) archive: Option<u64>,
    pub(crate) backups: Option<u64>,
    pub(crate) exports: Option<u64>,
    pub(crate) database: Option<u64>,
}

impl Sizes {
    pub(crate) fn subjects(&self) -> [(&'static str, Option<u64>); 4] {
        [
            (ARCHIVE, self.archive),
            (BACKUPS, self.backups),
            (EXPORTS, self.exports),
            (DATABASE, self.database),
        ]
    }

    /// The newest sample of each subject in `rows` (the oldest first).
    pub(crate) fn from_samples(rows: &[SampleRow]) -> Self {
        let mut sizes = Self::default();
        for row in rows {
            let value = u64::try_from(row.bytes).ok();
            match row.subject.as_str() {
                ARCHIVE => sizes.archive = value,
                BACKUPS => sizes.backups = value,
                EXPORTS => sizes.exports = value,
                DATABASE => sizes.database = value,
                _ => {}
            }
        }
        sizes
    }
}

/// The bytes of the files under `path`. Symlinks are neither followed nor counted; a folder
/// that cannot be read adds nothing; `None` only when `cancel` fired half-way.
pub(crate) fn dir_size(path: &Path, cancel: &CancellationToken) -> Option<u64> {
    let mut total = 0_u64;
    let mut pending = vec![path.to_path_buf()];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            if cancel.is_cancelled() {
                return None;
            }
            let Ok(metadata) = std::fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if metadata.is_dir() {
                pending.push(entry.path());
            } else if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    Some(total)
}

/// The three kinds' sizes over every online part, on a blocking thread; the database's is filled
/// in by the caller. A registry that cannot be read leaves the three folders of the data
/// folder as they are, which is only a measurement.
pub(crate) async fn measure_folders(paths: &DataPaths, cancel: &CancellationToken) -> Sizes {
    let paths = paths.clone();
    let cancel = cancel.clone();
    tokio::task::spawn_blocking(move || {
        let sum = |dirs: Vec<std::path::PathBuf>| -> Option<u64> {
            let mut total = 0_u64;
            for dir in dirs {
                total = total.saturating_add(dir_size(&dir, &cancel)?);
            }
            Some(total)
        };
        match roots::load(&paths) {
            Ok(storage) => {
                let of = |kind| {
                    storage
                        .online_dirs(kind)
                        .into_iter()
                        .map(|(_, dir)| dir)
                        .collect::<Vec<_>>()
                };
                Sizes {
                    archive: sum(of(Kind::Archive)),
                    backups: sum(of(Kind::Backups)),
                    exports: sum(of(Kind::Exports)),
                    database: None,
                }
            }
            Err(error) => {
                tracing::warn!(%error, "the storage registry cannot be read; measuring the data folder only");
                Sizes {
                    archive: sum(vec![paths.archive.clone()]),
                    backups: sum(vec![paths.backups.clone()]),
                    exports: sum(vec![paths.exports.clone()]),
                    database: None,
                }
            }
        }
    })
    .await
    .unwrap_or_default()
}

#[cfg(test)]
mod tests;
