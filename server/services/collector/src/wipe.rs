//! Removing the collected archive on the owner's cleanup (Q72 item 6). Only the collector
//! writes the archive, so only it deletes there. Nothing here logs a folder's name: it holds
//! a chat's title.

use std::fs;
use std::io;
use std::path::Path;

use homedeck_chats::layout::iter_chat_folders;
use server_common::tree::{TreeStats, tree_stats};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Wiped {
    pub(crate) chats: usize,
    pub(crate) files: u64,
    pub(crate) bytes: u64,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum WipeError {
    #[error("the archive's chat folders could not be listed")]
    Listing,
    #[error("a chat folder could not be removed; {removed} were removed before it")]
    Removing { removed: usize },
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

fn remove_folder(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests;
