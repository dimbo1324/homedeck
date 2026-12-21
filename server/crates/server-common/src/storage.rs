//! Storage in parts (`docs/storage-parts.md`): where each part lives, which part is active
//! for what, and the two names that leave the disk — an archive part's key and a media file's
//! path — each with the part's number in front when it is not part 1.
//!
//! A missing registry is one part, number 1, active for everything: today's behaviour.
//! Everything here is blocking file work and cheap enough for a hot path, except
//! [`Storage::verify_part`], which reads a whole `part.json`.

use std::path::{Path, PathBuf};

use crate::env::DataPaths;

mod keys;
mod meta;
mod registry;
mod resolve;

pub use keys::{KeyError, media_path, parse_media_path, parse_part_key, part_key};
pub use meta::{ArchiveState, ChatSpan, PartMeta};
pub use registry::{Active, PartEntry, Registry};
pub use resolve::{ResolveError, resolve_plain_file};

pub const REGISTRY_FILE: &str = "storage.toml";
pub const PART_FILE: &str = "part.json";
pub const PART_ONE_FILE: &str = "part-1.json";
pub const FIRST_PART: u32 = 1;
pub const MAX_PART: u32 = 99;
pub const PARTS_DIR_VARIABLE: &str = "HOMEDECK_PARTS_DIR";
pub const DEFAULT_PARTS_DIR: &str = "/data/parts";
/// The reason stored beside the status `deferred` of a media row whose file is in a part that
/// is not online: the row waits there, and is taken again when the part is back.
pub const PART_OFFLINE_REASON: &str = "part_offline";

/// What a part can hold. Each kind has exactly one active part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Archive,
    Backups,
    Exports,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Archive, Kind::Backups, Kind::Exports];

    /// The folder's name inside a part, and the word used in the API and the registry.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Archive => "archive",
            Self::Backups => "backups",
            Self::Exports => "exports",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

impl std::fmt::Display for Kind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("could not read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("could not write {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{path} is not valid: {reason}")]
    Invalid { path: PathBuf, reason: String },
    #[error("the storage registry is not valid: {0}")]
    BadRegistry(String),
    #[error("part {0} is not in the registry")]
    UnknownPart(u32),
    #[error("part {0} is already in the registry")]
    PartExists(u32),
    #[error("part {0} is active for {1} and cannot be detached")]
    PartActive(u32, Kind),
    #[error("part {0} is not attached")]
    NotAttached(u32),
    #[error("part {number} belongs to another installation")]
    ForeignPart { number: u32 },
}

/// The three folders of one part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartDirs {
    pub archive: PathBuf,
    pub backups: PathBuf,
    pub exports: PathBuf,
}

impl PartDirs {
    pub fn of(&self, kind: Kind) -> &Path {
        match kind {
            Kind::Archive => &self.archive,
            Kind::Backups => &self.backups,
            Kind::Exports => &self.exports,
        }
    }

    pub fn under(root: &Path) -> Self {
        Self {
            archive: root.join(Kind::Archive.as_str()),
            backups: root.join(Kind::Backups.as_str()),
            exports: root.join(Kind::Exports.as_str()),
        }
    }
}

/// The registry together with the places that give its numbers a folder.
#[derive(Debug, Clone)]
pub struct Storage {
    registry: Registry,
    part_one: PartDirs,
    parts_root: PathBuf,
    registry_path: PathBuf,
}

impl Storage {
    pub fn new(
        registry: Registry,
        part_one: PartDirs,
        parts_root: PathBuf,
        registry_path: PathBuf,
    ) -> Self {
        Self {
            registry,
            part_one,
            parts_root,
            registry_path,
        }
    }

    /// Reads `<config>/storage.toml`; a missing file is one part. The parts folder comes
    /// from `HOMEDECK_PARTS_DIR` (default `/data/parts`).
    pub fn load(paths: &DataPaths) -> Result<Self, StorageError> {
        Self::load_with(paths, parts_root_from_env())
    }

    pub fn load_with(paths: &DataPaths, parts_root: PathBuf) -> Result<Self, StorageError> {
        let registry_path = paths.config.join(REGISTRY_FILE);
        let registry = Registry::read(&registry_path)?.unwrap_or_else(Registry::single);
        Ok(Self::new(
            registry,
            PartDirs {
                archive: paths.archive.clone(),
                backups: paths.backups.clone(),
                exports: paths.exports.clone(),
            },
            parts_root,
            registry_path,
        ))
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn registry_path(&self) -> &Path {
        &self.registry_path
    }

    pub fn parts_root(&self) -> &Path {
        &self.parts_root
    }

    /// The folder of a part as a container sees it: part 1's own, `<parts>/<n>` for the rest.
    pub fn root_of(&self, number: u32) -> PathBuf {
        if number == FIRST_PART {
            self.part_one
                .archive
                .parent()
                .map_or_else(|| self.part_one.archive.clone(), Path::to_path_buf)
        } else {
            self.parts_root.join(number.to_string())
        }
    }

    /// The three folders of a part, or `None` for a number the registry does not know.
    pub fn dirs(&self, number: u32) -> Option<PartDirs> {
        self.registry.part(number)?;
        Some(if number == FIRST_PART {
            self.part_one.clone()
        } else {
            PartDirs::under(&self.root_of(number))
        })
    }

    pub fn dir(&self, number: u32, kind: Kind) -> Option<PathBuf> {
        self.dirs(number).map(|dirs| dirs.of(kind).to_path_buf())
    }

    pub fn active(&self, kind: Kind) -> u32 {
        self.registry.active.of(kind)
    }

    pub fn active_dir(&self, kind: Kind) -> PathBuf {
        let number = self.active(kind);
        self.dir(number, kind)
            .unwrap_or_else(|| self.part_one.of(kind).to_path_buf())
    }

    /// A part that is not active for `kind` is read only.
    pub fn is_sealed(&self, number: u32, kind: Kind) -> bool {
        self.active(kind) != number
    }

    /// Marked attached, and its `part.json` (part 1: its archive folder) is there. Which installation
    /// the disk belongs to is checked by [`Self::verify_part`], not here.
    pub fn is_online(&self, number: u32) -> bool {
        let Some(entry) = self.registry.part(number) else {
            return false;
        };
        if !entry.attached {
            return false;
        }
        if number == FIRST_PART {
            // Its parent is `/data`, which every container has: only the archive tells.
            return self.part_one.archive.is_dir();
        }
        std::fs::symlink_metadata(self.meta_path(number)).is_ok_and(|meta| meta.is_file())
    }

    /// The numbers of the online parts, oldest first.
    pub fn online_parts(&self) -> Vec<u32> {
        self.registry
            .parts
            .iter()
            .map(|entry| entry.number)
            .filter(|number| self.is_online(*number))
            .collect()
    }

    /// The registry's parts that are not online, oldest first: named in a plan or a report as
    /// "stays".
    pub fn offline_parts(&self) -> Vec<u32> {
        self.registry
            .parts
            .iter()
            .map(|entry| entry.number)
            .filter(|number| !self.is_online(*number))
            .collect()
    }

    /// The folders of `kind` in every online part, oldest first.
    pub fn online_dirs(&self, kind: Kind) -> Vec<(u32, PathBuf)> {
        self.online_parts()
            .into_iter()
            .filter_map(|number| self.dir(number, kind).map(|dir| (number, dir)))
            .collect()
    }

    /// Where a part's `part.json` lives. Part 1 has no folder of its own in a container (only
    /// `/data/archive`, `/data/config` and the others are mounted, never `/data`), so its file
    /// sits beside the registry, on the disk that holds the configuration.
    pub fn meta_path(&self, number: u32) -> PathBuf {
        if number == FIRST_PART {
            self.registry_path.with_file_name(PART_ONE_FILE)
        } else {
            self.root_of(number).join(PART_FILE)
        }
    }

    /// Part 1 without a file yet is what a system that never switched has: live, opened when
    /// the registry says. For any other part a missing file is an error.
    pub fn read_meta(&self, number: u32) -> Result<PartMeta, StorageError> {
        let path = self.meta_path(number);
        match PartMeta::read(&path) {
            Err(StorageError::Read { source, .. })
                if number == FIRST_PART && source.kind() == std::io::ErrorKind::NotFound =>
            {
                let entry = self
                    .registry
                    .part(FIRST_PART)
                    .ok_or(StorageError::UnknownPart(FIRST_PART))?;
                let mut meta =
                    PartMeta::new(FIRST_PART, &self.registry.installation, entry.opened_at);
                meta.archive = ArchiveState::Live;
                Ok(meta)
            }
            other => other,
        }
    }

    pub fn write_meta(&self, meta: &PartMeta) -> Result<(), StorageError> {
        meta.write(&self.meta_path(meta.number))
    }

    /// Reads `part.json` and checks that it names this part and this installation. A disk
    /// from another installation is refused here.
    pub fn verify_part(&self, number: u32) -> Result<PartMeta, StorageError> {
        let entry = self
            .registry
            .part(number)
            .ok_or(StorageError::UnknownPart(number))?;
        if !entry.attached {
            return Err(StorageError::NotAttached(number));
        }
        let meta = self.read_meta(number)?;
        let own = &self.registry.installation;
        if meta.number != number || (!own.is_empty() && meta.installation != *own) {
            return Err(StorageError::ForeignPart { number });
        }
        Ok(meta)
    }

    /// A media path as stored (`p2/chat_-1001/media/…` or the part-1 form) to the file, by
    /// today's rules: plain names only, no link on the way, a plain file at the end.
    pub fn resolve_media(&self, stored: &str) -> Result<PathBuf, ResolveError> {
        let (number, relative) = parse_media_path(stored).map_err(|_| ResolveError::Malformed)?;
        let dirs = self.dirs(number).ok_or(ResolveError::UnknownPart(number))?;
        if !self.is_online(number) {
            return Err(ResolveError::PartOffline(number));
        }
        resolve_plain_file(&dirs.archive, relative)
    }
}

/// `HOMEDECK_PARTS_DIR`, or `/data/parts`: where a container sees the parts after the first.
pub fn parts_root_from_env() -> PathBuf {
    std::env::var(PARTS_DIR_VARIABLE)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map_or_else(|| PathBuf::from(DEFAULT_PARTS_DIR), PathBuf::from)
}

/// Writes `bytes` to `path` through a temporary file beside it and a rename, so a reader
/// sees the old file or the new one and a crash leaves one of them.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    use std::io::Write;

    let failed = |source| StorageError::Write {
        path: path.to_path_buf(),
        source,
    };
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    let temp = path.with_file_name(format!(".{name}.{}.tmp", crate::ids::new_event_id()));
    let outcome = (|| {
        {
            let mut file = std::fs::File::options()
                .write(true)
                .create_new(true)
                .open(&temp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        std::fs::rename(&temp, path)
    })();
    if let Err(source) = outcome {
        let _ = std::fs::remove_file(&temp);
        return Err(failed(source));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
