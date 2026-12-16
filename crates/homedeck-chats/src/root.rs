//! Where the archive lives: choosing the root, checking a new one, moving the data.
//!
//! Every path comes in as an argument; nothing here reads the environment.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use crate::error::{ChatsError, Result};
use crate::layout::{LOCK_FILE, STATE_FILE, iter_chat_folders};
use crate::lock::ArchiveLock;

pub const DEFAULT_FOLDER: &str = "ChatImport";
const CLOUD_FOLDER_MARKER: &str = "onedrive";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootSource {
    Setting,
    /// `<Desktop>/ChatImport` with chats already in it.
    ExistingArchive,
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveRoot {
    pub path: PathBuf,
    pub source: RootSource,
}

pub fn resolve(setting: Option<&Path>, desktop: &Path) -> ArchiveRoot {
    if let Some(path) = setting.filter(|path| !path.as_os_str().is_empty()) {
        return ArchiveRoot {
            path: path.to_path_buf(),
            source: RootSource::Setting,
        };
    }
    let path = desktop.join(DEFAULT_FOLDER);
    let source = if holds_chats(&path) {
        RootSource::ExistingArchive
    } else {
        RootSource::Default
    };
    ArchiveRoot { path, source }
}

pub fn holds_chats(folder: &Path) -> bool {
    iter_chat_folders(folder)
        .is_ok_and(|chats| chats.iter().any(|chat| chat.join(STATE_FILE).is_file()))
}

/// The environment variables OneDrive sets to its folders.
pub const CLOUD_VARIABLES: [&str; 3] = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"];

/// The folders [`CLOUD_VARIABLES`] name on this machine, for [`is_cloud_synced`].
pub fn cloud_dirs_from_env() -> Vec<PathBuf> {
    CLOUD_VARIABLES
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect()
}

/// True under OneDrive, whose sync locks and duplicates data files: a folder named after it,
/// or one below `cloud_dirs` (the values of its environment variables).
pub fn is_cloud_synced(path: &Path, cloud_dirs: &[PathBuf]) -> bool {
    let target = resolved(path);
    comparable(&target)
        .iter()
        .any(|part| part.contains(CLOUD_FOLDER_MARKER))
        || cloud_dirs
            .iter()
            .any(|cloud| !cloud.as_os_str().is_empty() && is_inside(&target, &resolved(cloud)))
}

/// The real path: links and `..` resolved as far as the path exists, the rest as written.
fn resolved(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut current = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::ParentDir => {
                current.pop();
            }
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir => current.push(part),
            Component::Normal(_) => {
                current.push(part);
                if let Ok(real) = fs::canonicalize(&current) {
                    current = real;
                }
            }
        }
    }
    current
}

/// Windows and macOS ignore letter case by default, and for a refusal that is the safe
/// reading everywhere. The `\\?\` prefix appears only once a part of the path exists.
fn comparable(path: &Path) -> Vec<String> {
    path.components()
        .map(|part| {
            let text = part.as_os_str().to_string_lossy().to_lowercase();
            text.strip_prefix(r"\\?\")
                .map(str::to_string)
                .unwrap_or(text)
        })
        .collect()
}

fn is_inside(path: &Path, folder: &Path) -> bool {
    comparable(path).starts_with(&comparable(folder))
}

fn refuse<T>(message: impl Into<String>) -> Result<T> {
    Err(ChatsError::InvalidRoot(message.into()))
}

/// Refuses a root that cannot be used. `private_dirs` are homedeck's settings and data
/// folders: the Telegram session is there, so the archive must be apart from them both ways.
/// Without `move_data`, a folder with something in it is accepted only when it holds chats.
pub fn validate_new_root(
    new: &Path,
    old: &Path,
    private_dirs: &[PathBuf],
    move_data: bool,
) -> Result<()> {
    let target = resolved(new);
    let source = resolved(old);
    match (is_inside(&target, &source), is_inside(&source, &target)) {
        (true, true) => return refuse("the new folder is the current folder"),
        (true, false) => return refuse("the new folder must not be inside the current folder"),
        (false, true) => return refuse("the current folder must not be inside the new folder"),
        (false, false) => {}
    }
    for private in private_dirs {
        let private = resolved(private);
        if is_inside(&target, &private) || is_inside(&private, &target) {
            return refuse(
                "the archive must be apart from homedeck's own folders, which hold the \
                 Telegram session",
            );
        }
    }
    let occupied = fs::read_dir(&target).is_ok_and(|mut entries| entries.next().is_some());
    if occupied && (move_data || !holds_chats(&target)) {
        return refuse(format!(
            "{} is not empty{}",
            target.display(),
            if move_data { "" } else { " and holds no chats" }
        ));
    }
    fs::create_dir_all(&target).map_err(|error| ChatsError::io("create", &target, error))?;
    let probe = target.join(format!(".homedeck-probe-{}", std::process::id()));
    fs::write(&probe, b"").map_err(|error| ChatsError::io("write to", &target, error))?;
    fs::remove_file(&probe).map_err(|error| ChatsError::io("clean", &target, error))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MoveReport {
    /// Old entries that could not be deleted after a verified copy to another volume.
    pub left_behind: Vec<PathBuf>,
}

/// Moves everything but the lock file into the empty folder `new`. On one volume entries are
/// renamed, and a failure half-way renames them back; between volumes they are copied and
/// compared first, and the source is deleted only when all of it arrived.
pub fn move_root(lock: &ArchiveLock, new: &Path, private_dirs: &[PathBuf]) -> Result<MoveReport> {
    move_root_with(lock, new, private_dirs, &|from, to| fs::rename(from, to))
}

type Rename<'a> = &'a dyn Fn(&Path, &Path) -> io::Result<()>;

fn move_root_with(
    lock: &ArchiveLock,
    new: &Path,
    private_dirs: &[PathBuf],
    rename: Rename<'_>,
) -> Result<MoveReport> {
    let old = lock.root();
    validate_new_root(new, old, private_dirs, true)?;
    let names = entry_names(old)?;
    for (done, name) in names.iter().enumerate() {
        let Err(error) = rename(&old.join(name), &new.join(name)) else {
            continue;
        };
        if done == 0 && error.kind() == io::ErrorKind::CrossesDevices {
            return copy_root(old, new, &names);
        }
        for moved in names[..done].iter().rev() {
            rename(&new.join(moved), &old.join(moved))
                .map_err(|error| ChatsError::io("move back", &new.join(moved), error))?;
        }
        return Err(ChatsError::io("move", &old.join(name), error));
    }
    Ok(MoveReport::default())
}

fn entry_names(folder: &Path) -> Result<Vec<OsString>> {
    let failed = |error| ChatsError::io("list", folder, error);
    let mut names = Vec::new();
    for entry in fs::read_dir(folder).map_err(failed)? {
        let name = entry.map_err(failed)?.file_name();
        if name != LOCK_FILE {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

fn copy_root(old: &Path, new: &Path, names: &[OsString]) -> Result<MoveReport> {
    for name in names {
        if let Err(error) = copy_verified(&old.join(name), &new.join(name)) {
            for name in names {
                let _ = remove(&new.join(name));
            }
            return Err(error);
        }
    }
    Ok(MoveReport {
        left_behind: names
            .iter()
            .map(|name| old.join(name))
            .filter(|path| remove(path).is_err())
            .collect(),
    })
}

fn remove(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn copy_verified(from: &Path, to: &Path) -> Result<()> {
    let kind = fs::symlink_metadata(from)
        .map_err(|error| ChatsError::io("inspect", from, error))?
        .file_type();
    if kind.is_symlink() {
        return refuse(format!(
            "{} is a link; remove it before moving the archive",
            from.display()
        ));
    }
    if kind.is_dir() {
        fs::create_dir_all(to).map_err(|error| ChatsError::io("create", to, error))?;
        for name in entry_names(from)? {
            copy_verified(&from.join(&name), &to.join(&name))?;
        }
        return Ok(());
    }
    fs::copy(from, to).map_err(|error| ChatsError::io("copy", from, error))?;
    if checksum(from)? != checksum(to)? {
        return refuse(format!(
            "the copy of {} does not match; the old folder is kept",
            from.display()
        ));
    }
    Ok(())
}

fn checksum(path: &Path) -> Result<(u64, u32)> {
    let failed = |error| ChatsError::io("read", path, error);
    let mut file = File::open(path).map_err(failed)?;
    let mut hasher = crc32fast::Hasher::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        let read = file.read(&mut buffer).map_err(failed)?;
        if read == 0 {
            return Ok((size, hasher.finalize()));
        }
        size += read as u64;
        hasher.update(&buffer[..read]);
    }
}

#[cfg(test)]
mod tests;
