//! Which parts of the archive the indexer reads and in what order (docs/storage-parts.md,
//! "Reading several parts"), and how a part's progress rows are told apart.
//!
//! The rule everything here serves: a part that is not online, or a registry that cannot be
//! read, never causes a deletion. A registry that cannot be read is an error that ends the
//! pass; a part that cannot be read is left out of it.

use std::path::PathBuf;

use homedeck_chats::ChatState;
use server_common::env::DataPaths;
use server_common::storage::{
    ArchiveState, Kind, Storage, StorageError, parse_part_key, parts_root_from_env,
};

use crate::store::progress::ProgressRow;

/// Where the data folders and the parts after the first are, as this container sees them.
#[derive(Debug, Clone)]
pub(crate) struct Site {
    pub(crate) paths: DataPaths,
    pub(crate) parts_root: PathBuf,
}

impl Site {
    pub(crate) fn from_env(paths: DataPaths) -> Self {
        Self {
            paths,
            parts_root: parts_root_from_env(),
        }
    }

    pub(crate) fn storage(&self) -> Result<Storage, StorageError> {
        Storage::load_with(&self.paths, self.parts_root.clone())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PartRef {
    pub(crate) number: u32,
    pub(crate) root: PathBuf,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Layout {
    /// The part the archive is written to, when it is online and its disk is this installation's.
    pub(crate) active: Option<PartRef>,
    pub(crate) active_number: u32,
    /// Online parts that hold messages of their own and are read only, oldest first.
    pub(crate) sealed: Vec<PartRef>,
    /// Not attached, or attached with its `part.json` missing: nothing is read there and
    /// nothing is concluded from what is absent.
    pub(crate) offline: Vec<u32>,
    /// Online, but not read: holding only the copies a switch made, or whose file or disk
    /// cannot be trusted.
    pub(crate) skipped: Vec<u32>,
}

/// Sorted by part number, which is the order of their opening: the later part is the newer, so
/// reading in this order, the active part last, lets the newest version of a message win.
pub(crate) fn layout(storage: &Storage) -> Layout {
    let active_number = storage.active(Kind::Archive);
    let mut found = Layout {
        active_number,
        offline: storage.offline_parts(),
        ..Layout::default()
    };
    for number in storage.online_parts() {
        let Some(root) = storage.dir(number, Kind::Archive) else {
            continue;
        };
        let trusted = storage.verify_part(number);
        if number == active_number {
            match trusted {
                Ok(_) => found.active = Some(PartRef { number, root }),
                Err(error) => {
                    tracing::warn!(part = number, %error, "the active part cannot be trusted; it is not read");
                    found.skipped.push(number);
                }
            }
            continue;
        }
        match trusted {
            Ok(meta) if meta.archive == ArchiveState::Live => {
                found.sealed.push(PartRef { number, root });
            }
            Ok(_) => found.skipped.push(number),
            Err(error) => {
                tracing::warn!(part = number, %error, "a sealed part cannot be trusted; it is not read");
                found.skipped.push(number);
            }
        }
    }
    found
}

/// The rows that belong to part `number`, their names without the part's prefix.
pub(crate) fn own_rows(rows: Vec<ProgressRow>, number: u32) -> Vec<ProgressRow> {
    rows.into_iter()
        .filter_map(|row| match parse_part_key(&row.part) {
            Ok((owner, plain)) if owner == number => {
                let part = plain.to_string();
                Some(ProgressRow { part, ..row })
            }
            _ => None,
        })
        .collect()
}

/// A sealed part is read until what the database recorded equals what its `state.json` lists,
/// and not again. `rows` are the part's own, as [`own_rows`] gives them.
pub(crate) fn sealed_pending(state: &ChatState, rows: &[ProgressRow]) -> bool {
    state.chunks.iter().any(|(key, chunk)| {
        let name = format!("{key}.jsonl");
        let Some(row) = rows.iter().find(|row| row.part == name) else {
            return true;
        };
        row.mark().is_none() || i64::try_from(chunk.bytes).ok() != Some(row.bytes_indexed)
    })
}

#[cfg(test)]
mod tests;
