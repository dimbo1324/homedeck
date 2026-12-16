//! Where the collector keeps its files, for every front end alike.

use std::path::PathBuf;

use homedeck_core::AppPaths;

const MODULE_DIR: &str = "telegram";
const LIBRARY_FILE: &str = "chats.toml";
const SESSION_FILE: &str = "session.sqlite";

/// `<settings_dir>/telegram/chats.toml`, the library the collector watches.
pub fn library_path(paths: &AppPaths) -> PathBuf {
    paths.settings_dir().join(MODULE_DIR).join(LIBRARY_FILE)
}

/// `<data_dir>/telegram/session.sqlite`, the signed-in session (Q69, D8). Full access to the
/// account: it never goes into the archive, an export or a pack.
pub fn session_path(paths: &AppPaths) -> PathBuf {
    paths.data_dir().join(MODULE_DIR).join(SESSION_FILE)
}

/// Whether a session file with content is stored, without opening it.
pub fn session_present(paths: &AppPaths) -> bool {
    std::fs::metadata(session_path(paths)).is_ok_and(|metadata| metadata.len() > 0)
}
