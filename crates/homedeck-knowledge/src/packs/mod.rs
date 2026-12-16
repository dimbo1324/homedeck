//! Knowledge packs (guide §9.11): a slice of the Telegram archive that can be put on a flash
//! drive, brought back and searched on its own.
//!
//! ```text
//! <packs_root>/<pack_id>/
//!     pack.toml            the manifest
//!     archive/<slug>_<chat_id>/…    parts and state.json, in the archive's own format
//!     notes/<note_id>.md   notes of the pack
//!     checksums.sha256     SHA-256 of every other file
//! ```
//!
//! The packs root is [`homedeck_chats::layout::packs_dir`], `_packs` beside the chat folders:
//! its name begins with `_`, so the archive's walkers skip it, and it moves with the archive.
//! A pack can also be mounted from anywhere else a registry file points at.
//!
//! A pack may come from another computer, so everything read from one is untrusted: ids are
//! checked before they become a path, extraction goes through `homedeck-archive`'s safe
//! extraction with limits (invariant I7), and a folder is accepted only when it holds nothing
//! but what the format lists, links excluded, and every file matches its checksum.

mod create;
mod export;
mod files;
mod import;
mod manifest;
mod merge;
mod mounted;
mod registry;
mod verify;
mod zip_scan;

use std::path::{Path, PathBuf};

use homedeck_archive::ArchiveError;
use homedeck_chats::ChatsError;

pub use create::{
    MoveOutPreview, MoveOutReport, PackSelection, create_pack, move_out_period, preview_move_out,
};
pub use export::{export_and_remove, export_pack};
pub use import::{DEFAULT_LIMITS, import_pack};
pub use manifest::{PackChat, PackManifest, read_manifest};
pub use merge::{MergeReport, merge_back};
pub use mounted::{
    MountedSources, OverEverything, SkippedPack, mounted_sources, toolbox_over_everything,
};
pub use registry::{MountedPack, PackRegistry, pack_index_path};
pub use verify::{VerifyReport, verify_pack};

use crate::ids::is_id;

pub const SCHEMA: i64 = 1;
pub const MANIFEST_FILE: &str = "pack.toml";
pub const CHECKSUMS_FILE: &str = "checksums.sha256";
pub const ARCHIVE_DIR: &str = "archive";
pub const NOTES_DIR: &str = "notes";
pub const KIND_TELEGRAM_ARCHIVE: &str = "telegram-archive";
pub const FLOOR_REASON_PACKED: &str = "packed";
const MAX_SLUG_CHARS: usize = 64;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PacksError {
    #[error("cannot {action} {}: {source}", path.display())]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(transparent)]
    Archive(#[from] ArchiveError),

    #[error(transparent)]
    Chats(#[from] ChatsError),

    #[error("pack.toml is not valid: {0}")]
    Manifest(String),

    #[error("this pack has schema {0}; this homedeck reads schema 1")]
    UnsupportedSchema(i64),

    #[error("{0:?} is not a pack id: a UUID or a lowercase slug of letters, digits, '-' and '_'")]
    BadId(String),

    #[error("a pack with the id {0} is there already")]
    AlreadyExists(String),

    #[error("no pack {0}")]
    NoSuchPack(String),

    #[error("not a pack this version accepts: {0}")]
    Unsafe(String),

    #[error(
        "the pack does not match its checksums: {changed} changed, {missing} missing, {unlisted} not listed"
    )]
    Mismatch {
        changed: usize,
        missing: usize,
        unlisted: usize,
    },

    #[error("there is nothing to put in a pack: {0}")]
    Nothing(String),

    #[error("packs are written as .zip or .7z, not {0}")]
    Format(String),

    #[error("the pack registry is not valid: {0}")]
    Registry(String),
}

pub type Result<T, E = PacksError> = std::result::Result<T, E>;

impl PacksError {
    pub(crate) fn io(action: &'static str, path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            action,
            path: path.to_path_buf(),
            source,
        }
    }
}

/// A pack id may become a folder name and a file name, so it is a UUID or a short lowercase
/// slug, never a path.
pub fn valid_pack_id(id: &str) -> bool {
    is_id(id)
        || (!id.is_empty()
            && id.chars().count() <= MAX_SLUG_CHARS
            && id.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
            && id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_'))
}

pub(crate) fn checked_id(id: &str) -> Result<&str> {
    if valid_pack_id(id) {
        Ok(id)
    } else {
        Err(PacksError::BadId(id.to_string()))
    }
}

/// `<packs_root>/<id>`; the id is checked first.
pub fn pack_dir(packs_root: &Path, id: &str) -> Result<PathBuf> {
    Ok(packs_root.join(checked_id(id)?))
}
