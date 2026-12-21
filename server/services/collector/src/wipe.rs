//! Removing the collected archive on the owner's cleanup (Q72 item 6). Only the collector
//! writes the archive, so only it deletes there. Nothing here logs a folder's name: it holds
//! a chat's title.

use std::fs;
use std::io;
use std::path::Path;

use homedeck_chats::layout::iter_chat_folders;
use server_common::storage::{FIRST_PART, Kind, Storage};
use server_common::tree::{TreeStats, tree_stats};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Wiped {
    pub(crate) chats: usize,
    pub(crate) files: u64,
    pub(crate) bytes: u64,
}

/// What a wipe of every online part removed, and the parts it could not reach.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WipedParts {
    pub(crate) wiped: Wiped,
    pub(crate) offline: Vec<u32>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum WipeError {
    #[error("the archive's chat folders could not be listed")]
    Listing,
    #[error("a chat folder could not be removed; {removed} were removed before it")]
    Removing { removed: usize },
    #[error("the storage registry cannot be read; nothing was removed")]
    Registry,
}

/// Deletes every chat folder under `root` and keeps `root` itself and the service files
/// beside the folders (names beginning with `_`). A link is never entered: `iter_chat_folders`
/// skips it, and removing a folder removes a link inside it without following it. Blocking.
pub(crate) fn wipe_archive(root: &Path) -> Result<Wiped, WipeError> {
    let folders = iter_chat_folders(root).map_err(|_| {
        tracing::warn!("the archive could not be listed for a wipe");
        WipeError::Listing
    })?;
    let mut wiped = Wiped::default();
    for folder in folders {
        if folder.parent() != Some(root) {
            continue;
        }
        let stats = tree_stats(&folder).unwrap_or_else(|error| {
            tracing::debug!(kind = ?error.kind(), "a chat folder could not be measured");
            TreeStats::default()
        });
        if let Err(error) = remove_folder(&folder) {
            tracing::warn!(kind = ?error.kind(), "a chat folder could not be removed");
            return Err(WipeError::Removing {
                removed: wiped.chats,
            });
        }
        wiped.chats += 1;
        wiped.files = wiped.files.saturating_add(stats.files);
        wiped.bytes = wiped.bytes.saturating_add(stats.bytes);
    }
    Ok(wiped)
}

/// Wipes the archive of every online part, oldest first. A part that is not attached, or whose
/// disk belongs to another installation, is left as it is and named: it may come back with its
/// archive intact, and a stranger's disk is never ours to empty. Part 1 whose archive folder
/// does not exist yet is not "offline", it just has nothing in it. Blocking.
pub(crate) fn wipe_parts(storage: &Storage) -> Result<WipedParts, WipeError> {
    let mut total = Wiped::default();
    let mut offline: Vec<u32> = storage
        .offline_parts()
        .into_iter()
        .filter(|number| {
            *number != FIRST_PART
                || storage
                    .registry()
                    .part(FIRST_PART)
                    .is_some_and(|entry| !entry.attached)
        })
        .collect();
    for (number, root) in storage.online_dirs(Kind::Archive) {
        if storage.verify_part(number).is_err() {
            tracing::warn!(
                part = number,
                "a part could not be verified; it was not wiped"
            );
            offline.push(number);
            continue;
        }
        let wiped = wipe_archive(&root)?;
        total.chats += wiped.chats;
        total.files = total.files.saturating_add(wiped.files);
        total.bytes = total.bytes.saturating_add(wiped.bytes);
    }
    offline.sort_unstable();
    Ok(WipedParts {
        wiped: total,
        offline,
    })
}

fn remove_folder(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests;
