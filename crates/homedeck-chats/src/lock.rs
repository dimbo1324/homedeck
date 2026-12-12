//! One writer per archive: an operating-system lock on `_homedeck.lock`.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use crate::error::{ChatsError, Result};
use crate::layout::lock_path;

/// Held for as long as the process writes to the archive. The system releases the lock when
/// the process ends in any way, so a crash leaves nothing to clean up. Functions that change
/// a whole archive take one by reference, which makes forgetting it a compile error.
#[derive(Debug)]
pub struct ArchiveLock {
    root: PathBuf,
    _file: File,
}

impl ArchiveLock {
    /// [`ChatsError::Locked`] when another writer holds the archive. Creates the root.
    pub fn acquire(root: &Path) -> Result<Self> {
        fs::create_dir_all(root).map_err(|error| ChatsError::io("create", root, error))?;
        let path = lock_path(root);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|error| ChatsError::io("open", &path, error))?;
        match file.try_lock() {
            Ok(()) => Ok(Self {
                root: root.to_path_buf(),
                _file: file,
            }),
            Err(TryLockError::WouldBlock) => Err(ChatsError::Locked {
                root: root.to_path_buf(),
            }),
            Err(TryLockError::Error(error)) => Err(ChatsError::io("lock", &path, error)),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}
