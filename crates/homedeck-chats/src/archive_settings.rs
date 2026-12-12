//! Which archive the application reads: the two keys of `<settings_dir>/telegram.json` that
//! belong to the archive, and nothing else in that file.
//!
//! The file is shared with other parts of homedeck. Saving reads it again, changes only
//! `archive_root` and `use_demo`, and writes it back whole and atomically, so a key written by
//! someone else survives. A file that does not parse, or is not an object, is never replaced.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::error::{ChatsError, Result};
use crate::fileio::atomic_write;
use crate::root::{ArchiveRoot, RootSource, resolve};

pub const FILE_NAME: &str = "telegram.json";
pub const DEMO_FOLDER: &str = "demo-archive";
const ROOT_KEY: &str = "archive_root";
const DEMO_KEY: &str = "use_demo";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArchiveSettings {
    /// `None` means the default place.
    pub archive_root: Option<PathBuf>,
    /// Read the invented demo archive instead of a real one.
    pub use_demo: bool,
}

pub fn settings_path(settings_dir: &Path) -> PathBuf {
    settings_dir.join(FILE_NAME)
}

/// `<data_dir>/telegram/demo-archive`.
pub fn demo_root(data_dir: &Path) -> PathBuf {
    data_dir.join("telegram").join(DEMO_FOLDER)
}

fn unreadable<T>(path: &Path, reason: impl Into<String>) -> Result<T> {
    Err(ChatsError::SettingsUnreadable {
        path: path.to_path_buf(),
        reason: reason.into(),
    })
}

fn read_object(path: &Path) -> Result<Map<String, Value>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(error) => return Err(ChatsError::io("read", path, error)),
    };
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => unreadable(path, "the file is not a JSON object"),
        Err(error) => unreadable(path, format!("the file is not valid JSON ({error})")),
    }
}

/// A missing file is the default settings. A file that cannot be read, or holds one of the
/// two keys with a value of the wrong kind, is an error: guessing could point at another
/// archive.
pub fn load(settings_dir: &Path) -> Result<ArchiveSettings> {
    let path = settings_path(settings_dir);
    let map = read_object(&path)?;
    let archive_root = match map.get(ROOT_KEY) {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text.trim().is_empty() => None,
        Some(Value::String(text)) => Some(PathBuf::from(text)),
        Some(_) => return unreadable(&path, "archive_root is neither text nor null"),
    };
    let use_demo = match map.get(DEMO_KEY) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return unreadable(&path, "use_demo is not true or false"),
    };
    Ok(ArchiveSettings {
        archive_root,
        use_demo,
    })
}

pub fn save(settings_dir: &Path, settings: &ArchiveSettings) -> Result<()> {
    let path = settings_path(settings_dir);
    let mut map = read_object(&path)?;
    map.insert(
        ROOT_KEY.to_string(),
        match &settings.archive_root {
            Some(root) => Value::String(root.to_string_lossy().into_owned()),
            None => Value::Null,
        },
    );
    map.insert(DEMO_KEY.to_string(), Value::Bool(settings.use_demo));
    let mut bytes = serde_json::to_vec_pretty(&Value::Object(map))
        .map_err(|error| ChatsError::io("encode", &path, io::Error::other(error)))?;
    bytes.push(b'\n');
    fs::create_dir_all(settings_dir)
        .map_err(|error| ChatsError::io("create", settings_dir, error))?;
    atomic_write(&path, &bytes)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Demo,
    Setting,
    ExistingArchive,
    Default,
}

impl ArchiveKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Demo => "demo",
            Self::Setting => "setting",
            Self::ExistingArchive => "existing_archive",
            Self::Default => "default",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveArchive {
    pub root: PathBuf,
    pub kind: ArchiveKind,
}

impl ActiveArchive {
    pub fn is_demo(&self) -> bool {
        self.kind == ArchiveKind::Demo
    }
}

/// The archive the settings point at: the demo, the chosen folder, or `<Desktop>/ChatImport`.
pub fn active_archive(
    settings: &ArchiveSettings,
    desktop: &Path,
    data_dir: &Path,
) -> ActiveArchive {
    if settings.use_demo {
        return ActiveArchive {
            root: demo_root(data_dir),
            kind: ArchiveKind::Demo,
        };
    }
    let ArchiveRoot { path, source } = resolve(settings.archive_root.as_deref(), desktop);
    ActiveArchive {
        root: path,
        kind: match source {
            RootSource::Setting => ArchiveKind::Setting,
            RootSource::ExistingArchive => ArchiveKind::ExistingArchive,
            RootSource::Default => ArchiveKind::Default,
        },
    }
}

#[cfg(test)]
mod tests;
