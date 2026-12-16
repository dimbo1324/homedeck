//! Crash-safe file primitives: a temporary file next to the target, `sync`, `rename`;
//! synced appends; a walk that never follows links. Data files are never kept open.
//!
//! Every change to the disk goes through [`Fs`], so a test can make the N-th operation fail
//! ([`FailingFs`]) and check what a crash at that point leaves behind.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use crate::error::{ChatsError, Result};

const RETRY_DELAYS_MS: [u64; 10] = [20, 40, 80, 160, 320, 640, 800, 800, 800, 800];
const TEMP_NAME_ATTEMPTS: usize = 16;

pub trait Fs {
    /// Creates a new file (it must not exist), writes everything and syncs it.
    fn write_new(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;
    fn append(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    /// Cuts an existing file to `len` bytes and syncs it.
    fn truncate(&self, path: &Path, len: u64) -> io::Result<()>;
    fn sync_dir(&self, dir: &Path) -> io::Result<()>;
}

impl<T: Fs + ?Sized> Fs for &T {
    fn write_new(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        (**self).write_new(path, bytes)
    }

    fn append(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        (**self).append(path, bytes)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        (**self).rename(from, to)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        (**self).remove_file(path)
    }

    fn truncate(&self, path: &Path, len: u64) -> io::Result<()> {
        (**self).truncate(path, len)
    }

    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        (**self).sync_dir(dir)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RealFs;

impl Fs for RealFs {
    fn write_new(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(bytes)?;
        file.sync_all()
    }

    fn append(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut file = OpenOptions::new().append(true).create(true).open(path)?;
        file.write_all(bytes)?;
        file.sync_data()
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }

    fn truncate(&self, path: &Path, len: u64) -> io::Result<()> {
        let file = OpenOptions::new().write(true).open(path)?;
        file.set_len(len)?;
        file.sync_all()
    }

    #[cfg(unix)]
    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        fs::File::open(dir)?.sync_all()
    }

    #[cfg(not(unix))]
    fn sync_dir(&self, _dir: &Path) -> io::Result<()> {
        Ok(())
    }
}

/// An [`Fs`] that breaks on a chosen call: the writing operations (`write_new`, `append`,
/// `rename`, `remove_file`, `truncate`) are counted from 1, and the chosen one fails with an injected
/// error. With [`FailingFs::crash_at`] every later call fails too, as if the process had
/// died there.
#[derive(Debug)]
pub struct FailingFs<F = RealFs> {
    inner: F,
    fail_at: usize,
    stays_down: bool,
    calls: AtomicUsize,
}

impl FailingFs<RealFs> {
    pub fn fail_once_at(call: usize) -> Self {
        Self::wrapping(RealFs, call, false)
    }

    pub fn crash_at(call: usize) -> Self {
        Self::wrapping(RealFs, call, true)
    }
}

impl<F: Fs> FailingFs<F> {
    pub fn wrapping(inner: F, fail_at: usize, stays_down: bool) -> Self {
        Self {
            inner,
            fail_at,
            stays_down,
            calls: AtomicUsize::new(0),
        }
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn gate(&self) -> io::Result<()> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        if call == self.fail_at || (self.stays_down && call > self.fail_at) {
            return Err(io::Error::other(format!("injected failure at call {call}")));
        }
        Ok(())
    }
}

impl<F: Fs> Fs for FailingFs<F> {
    fn write_new(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.gate()?;
        self.inner.write_new(path, bytes)
    }

    fn append(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.gate()?;
        self.inner.append(path, bytes)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.gate()?;
        self.inner.rename(from, to)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        self.gate()?;
        self.inner.remove_file(path)
    }

    fn truncate(&self, path: &Path, len: u64) -> io::Result<()> {
        self.gate()?;
        self.inner.truncate(path, len)
    }

    fn sync_dir(&self, dir: &Path) -> io::Result<()> {
        self.inner.sync_dir(dir)
    }
}

/// ERROR_SHARING_VIOLATION (32) and ERROR_ACCESS_DENIED (5): an antivirus or an indexer
/// holds the file for a moment. On other systems 5 is `EIO`, which must never be retried.
#[cfg(windows)]
fn is_sharing_violation(error: &io::Error) -> bool {
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    matches!(
        error.raw_os_error(),
        Some(ERROR_SHARING_VIOLATION | ERROR_ACCESS_DENIED)
    )
}

#[cfg(not(windows))]
fn is_sharing_violation(_error: &io::Error) -> bool {
    false
}

fn retry<T>(
    delays_ms: &[u64],
    retryable: impl Fn(&io::Error) -> bool,
    mut operation: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    for delay in delays_ms {
        match operation() {
            Err(error) if retryable(&error) => thread::sleep(Duration::from_millis(*delay)),
            outcome => return outcome,
        }
    }
    operation()
}

fn retry_sharing<T>(operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    retry(&RETRY_DELAYS_MS, is_sharing_violation, operation)
}

pub fn replace_file_with(fs: &impl Fs, source: &Path, target: &Path) -> Result<()> {
    retry_sharing(|| fs.rename(source, target))
        .map_err(|error| ChatsError::io("replace", target, error))
}

pub fn replace_file(source: &Path, target: &Path) -> Result<()> {
    replace_file_with(&RealFs, source, target)
}

pub fn unlink_file_with(fs: &impl Fs, path: &Path, missing_ok: bool) -> Result<()> {
    match retry_sharing(|| fs.remove_file(path)) {
        Err(error) if missing_ok && error.kind() == io::ErrorKind::NotFound => Ok(()),
        outcome => outcome.map_err(|error| ChatsError::io("remove", path, error)),
    }
}

pub fn unlink_file(path: &Path, missing_ok: bool) -> Result<()> {
    unlink_file_with(&RealFs, path, missing_ok)
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn temp_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let unique = format!(
        "{:x}{:x}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    path.with_file_name(format!(".{}.{unique}.tmp", name.unwrap_or_default()))
}

/// Writes `bytes` so that after a crash the file is either the old one or the new one: a
/// temporary file in the same folder (a rename is atomic only on one volume), synced, renamed
/// over the target, and on Unix the folder synced as well.
pub fn atomic_write_with(fs: &impl Fs, path: &Path, bytes: &[u8]) -> Result<()> {
    let mut written = None;
    for _ in 0..TEMP_NAME_ATTEMPTS {
        let temp = temp_path(path);
        match fs.write_new(&temp, bytes) {
            Ok(()) => {
                written = Some(temp);
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                let _ = fs.remove_file(&temp);
                return Err(ChatsError::io("write", &temp, error));
            }
        }
    }
    let temp = written.ok_or_else(|| {
        ChatsError::io(
            "write",
            path,
            io::Error::new(io::ErrorKind::AlreadyExists, "no free temporary name"),
        )
    })?;
    if let Err(error) = replace_file_with(fs, &temp, path) {
        let _ = fs.remove_file(&temp);
        return Err(error);
    }
    if let Some(folder) = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        fs.sync_dir(folder)
            .map_err(|error| ChatsError::io("sync", folder, error))?;
    }
    Ok(())
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    atomic_write_with(&RealFs, path, bytes)
}

/// The block read when a file is hashed or copied.
pub const IO_BLOCK_BYTES: usize = 64 * 1024;

/// `create_dir_all`, with the folder named in the error.
pub fn create_dir(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder).map_err(|error| ChatsError::io("create", folder, error))
}

/// Appends and syncs before returning; the file is closed again right away.
pub fn append_line_with(fs: &impl Fs, path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(folder) = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        create_dir(folder)?;
    }
    fs.append(path, bytes)
        .map_err(|error| ChatsError::io("append to", path, error))
}

pub fn append_line(path: &Path, bytes: &[u8]) -> Result<()> {
    append_line_with(&RealFs, path, bytes)
}

#[cfg(test)]
#[derive(Debug, Clone)]
pub struct WalkEntry {
    pub path: PathBuf,
    /// From the entry itself, never from what a link points to: a link (and on Windows a
    /// junction) reports `is_symlink`.
    pub file_type: fs::FileType,
}

/// Every non-directory entry under `root`, folders in name order. Links are yielded and never
/// entered (I7). `skip_dir` decides which folders are not entered. A folder that cannot be
/// read yields one `Err` and the walk goes on.
#[cfg(test)]
pub fn walk_files<'a>(
    root: &Path,
    skip_dir: impl Fn(&Path) -> bool + 'a,
) -> impl Iterator<Item = Result<WalkEntry>> + 'a {
    Walk {
        stack: vec![root.to_path_buf()],
        pending: Vec::new(),
        skip_dir,
    }
}

#[cfg(test)]
struct Walk<F> {
    stack: Vec<PathBuf>,
    pending: Vec<Result<WalkEntry>>,
    skip_dir: F,
}

#[cfg(test)]
impl<F: Fn(&Path) -> bool> Walk<F> {
    fn read_folder(&mut self, folder: &Path) {
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) => {
                self.pending
                    .push(Err(ChatsError::io("list", folder, error)));
                return;
            }
        };
        let mut found = Vec::new();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    self.pending
                        .push(Err(ChatsError::io("list", folder, error)));
                    continue;
                }
            };
            match entry.file_type() {
                Ok(file_type) => found.push((entry.file_name(), entry.path(), file_type)),
                Err(error) => {
                    self.pending
                        .push(Err(ChatsError::io("inspect", &entry.path(), error)))
                }
            }
        }
        found.sort_by(|left, right| left.0.cmp(&right.0));
        for (_, path, file_type) in found.into_iter().rev() {
            if file_type.is_dir() {
                if !(self.skip_dir)(&path) {
                    self.stack.push(path);
                }
            } else {
                self.pending.push(Ok(WalkEntry { path, file_type }));
            }
        }
    }
}

#[cfg(test)]
impl<F: Fn(&Path) -> bool> Iterator for Walk<F> {
    type Item = Result<WalkEntry>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(item) = self.pending.pop() {
                return Some(item);
            }
            let folder = self.stack.pop()?;
            self.read_folder(&folder);
        }
    }
}

#[cfg(test)]
mod tests;
