//! Taking over the settings of the Python ChatImport (guide §14.2): its `config.toml`, its
//! `chats.toml` and the folder of its archive. A plan is made first and shown; nothing is
//! written until the person applies it.
//!
//! ChatImport's session file is never read or copied: it is full access to the account, and
//! the person signs in again instead (§14.3). `api_hash` goes into the OS credential store,
//! never into a file, and the plan's `Debug` output does not show it.

use std::path::{Path, PathBuf};

use homedeck_chats::archive_settings::{self, ArchiveSettings};
use homedeck_chats::library::load_library;
use homedeck_chats::root::holds_chats;
use homedeck_core::AppPaths;
use serde_json::{Map, Value};

use crate::error::{Result, TelegramError};
use crate::secret::SecretString;
use crate::settings::{self, TelegramSettings};

/// The folder name ChatImport gives its data folder and appends to its archive root.
const APP_NAME: &str = "ChatImport";
const CONFIG_FILE: &str = "config.toml";
const LIBRARY_FILE: &str = "chats.toml";

/// The groups of `config.toml` that are fields of [`TelegramSettings`] under the same name.
const MAPPED_GROUPS: [&str; 10] = [
    "telegram", "output", "library", "recheck", "live", "backfill", "disk", "watch", "media",
    "events",
];

/// Keys handled by hand rather than copied into a group.
const API_HASH: (&str, &str) = ("telegram", "api_hash");
const ROOT_DIR: (&str, &str) = ("output", "root_dir");
const LIBRARY_FILE_KEY: (&str, &str) = ("library", "file");

/// What is left behind on purpose, and why.
const NOT_CARRIED: [(&str, &str, &str); 3] = [
    (
        "output",
        "include_raw",
        "homedeck never writes Telegram's raw data",
    ),
    ("backfill", "use_takeout", "ChatImport never used it"),
    (
        "collector",
        "enabled",
        "collection starts after a sign-in in homedeck",
    ),
];
const NOT_NEEDED_GROUPS: [(&str, &str); 2] = [
    ("merged", "homedeck exports one chat at a time, on request"),
    ("search", "homedeck builds its own search index"),
];

/// Where ChatImport keeps `config.toml` on this system (`platformdirs.user_data_dir`).
pub fn default_source_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
    });
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        });
    base.map(|base| base.join(APP_NAME))
}

/// A key of ChatImport's configuration that is not taken over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub key: String,
    pub reason: String,
}

/// ChatImport's library, found beside its configuration or where `[library] file` points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibrarySource {
    pub path: PathBuf,
    pub entries: usize,
    /// homedeck already has a library with entries; it is kept and this one is not copied.
    pub kept_existing: bool,
}

/// What applying would do. Built from files only; nothing is written.
pub struct ImportPlan {
    pub source: PathBuf,
    pub settings: TelegramSettings,
    pub imported: Vec<String>,
    pub skipped: Vec<Skipped>,
    pub api_hash: Option<SecretString>,
    pub library: Option<LibrarySource>,
    /// ChatImport's archive folder when it exists and holds chats.
    pub archive_root: Option<PathBuf>,
}

impl std::fmt::Debug for ImportPlan {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ImportPlan")
            .field("source", &self.source)
            .field("imported", &self.imported)
            .field("skipped", &self.skipped)
            .field("api_hash", &self.api_hash.as_ref().map(|_| "<stored>"))
            .field("library", &self.library)
            .field("archive_root", &self.archive_root)
            .finish_non_exhaustive()
    }
}

fn invalid(message: impl Into<String>) -> TelegramError {
    TelegramError::InvalidSettings(message.into())
}

fn to_json(value: &toml::Value) -> Option<Value> {
    serde_json::to_value(value).ok()
}

/// `output.root_dir` as ChatImport reads it: `~` and variables expanded, `ChatImport`
/// appended unless the path already ends with it.
fn chatimport_root(value: &str) -> Option<PathBuf> {
    let expanded = expand(value.trim())?;
    let path = PathBuf::from(expanded);
    let named = path
        .file_name()
        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(APP_NAME));
    Some(if named { path } else { path.join(APP_NAME) })
}

/// `~` at the start and `$NAME`, `${NAME}` or `%NAME%` anywhere, as Python's `expanduser`
/// and `expandvars` read them. An unknown variable stays as written.
fn expand(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok();
    let mut text = match (value.strip_prefix('~'), &home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            format!("{home}{rest}")
        }
        _ => value.to_string(),
    };
    let pattern = variable_references(&text);
    for (written, name) in pattern {
        if let Ok(found) = std::env::var(&name) {
            text = text.replacen(&written, &found, 1);
        }
    }
    Some(text)
}

/// The variable references in `text`: what is written and the variable's name.
fn variable_references(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    while index < chars.len() {
        let rest = &chars[index..];
        let (end, name) = match rest {
            ['$', '{', ..] => rest
                .iter()
                .position(|c| *c == '}')
                .map(|close| (close + 1, rest[2..close].iter().collect::<String>())),
            ['$', ..] => {
                let length = rest[1..].iter().take_while(|c| is_name(**c)).count();
                (length > 0).then(|| (length + 1, rest[1..=length].iter().collect()))
            }
            ['%', ..] => rest[1..]
                .iter()
                .position(|c| *c == '%')
                .map(|close| (close + 2, rest[1..=close].iter().collect())),
            _ => None,
        }
        .filter(|(_, name): &(usize, String)| !name.is_empty() && name.chars().all(is_name))
        .unwrap_or((1, String::new()));
        if !name.is_empty() {
            found.push((rest[..end].iter().collect(), name));
        }
        index += end;
    }
    found
}

/// Reads ChatImport's configuration in `source` and works out what would be taken over,
/// starting from the settings homedeck has now.
pub fn plan_import(
    source: &Path,
    current: &TelegramSettings,
    existing_library: &Path,
) -> Result<ImportPlan> {
    let config_path = source.join(CONFIG_FILE);
    let text = std::fs::read_to_string(&config_path).map_err(|error| TelegramError::Io {
        action: "read",
        path: config_path.clone(),
        source: error,
    })?;
    let config: toml::Table = text
        .parse()
        .map_err(|_| invalid(format!("{} is not valid TOML", config_path.display())))?;
    let Ok(Value::Object(mut merged)) = serde_json::to_value(current) else {
        return Err(invalid("the current settings cannot be read"));
    };
    let mut plan = ImportPlan {
        source: source.to_path_buf(),
        settings: current.clone(),
        imported: Vec::new(),
        skipped: Vec::new(),
        api_hash: None,
        library: None,
        archive_root: None,
    };
    let mut library_file: Option<PathBuf> = None;
    for (group, value) in &config {
        if let Some((_, reason)) = NOT_NEEDED_GROUPS.iter().find(|(name, _)| name == group) {
            plan.skip(group, reason);
            continue;
        }
        let Some(table) = value.as_table() else {
            plan.skip(group, "not a section");
            continue;
        };
        if !MAPPED_GROUPS.contains(&group.as_str()) {
            plan.skip(group, "homedeck has no such section");
            continue;
        }
        for (key, value) in table {
            plan.take(group, key, value, &mut merged, &mut library_file);
        }
    }
    plan.settings = serde_json::from_value(Value::Object(merged))
        .map_err(|error| invalid(format!("the imported settings do not fit: {error}")))?;
    plan.settings.collector = current.collector.clone();
    plan.settings.validate()?;
    plan.library = find_library(source, library_file, existing_library);
    Ok(plan)
}

impl ImportPlan {
    fn skip(&mut self, key: &str, reason: &str) {
        self.skipped.push(Skipped {
            key: key.to_string(),
            reason: reason.to_string(),
        });
    }

    fn take(
        &mut self,
        group: &str,
        key: &str,
        value: &toml::Value,
        merged: &mut Map<String, Value>,
        library_file: &mut Option<PathBuf>,
    ) {
        let name = format!("{group}.{key}");
        if (group, key) == API_HASH {
            match value
                .as_str()
                .map(str::trim)
                .filter(|hash| !hash.is_empty())
            {
                Some(hash) => {
                    self.api_hash = Some(SecretString::new(hash));
                    self.imported.push(name);
                }
                None => self.skip(&name, "empty"),
            }
            return;
        }
        if (group, key) == ROOT_DIR {
            match value.as_str().and_then(chatimport_root) {
                Some(root) if holds_chats(&root) => {
                    self.archive_root = Some(root);
                    self.imported.push(name);
                }
                Some(_) => self.skip(&name, "the folder holds no archive"),
                None => self.skip(
                    &name,
                    "empty: the archive stays where homedeck looks for it",
                ),
            }
            return;
        }
        if (group, key) == LIBRARY_FILE_KEY {
            *library_file = value
                .as_str()
                .and_then(expand)
                .map(PathBuf::from)
                .filter(|path| path.is_absolute());
            return;
        }
        if let Some((_, _, reason)) = NOT_CARRIED
            .iter()
            .find(|(section, field, _)| *section == group && *field == key)
        {
            self.skip(&name, reason);
            return;
        }
        let Some(Value::Object(target)) = merged.get_mut(group) else {
            self.skip(&name, "homedeck has no such section");
            return;
        };
        let (Some(previous), Some(fresh)) = (target.get(key).cloned(), to_json(value)) else {
            self.skip(&name, "homedeck has no such setting");
            return;
        };
        target.insert(key.to_string(), fresh);
        let fits =
            serde_json::from_value::<TelegramSettings>(Value::Object(merged.clone())).is_ok();
        if fits {
            self.imported.push(name);
        } else {
            if let Some(Value::Object(target)) = merged.get_mut(group) {
                target.insert(key.to_string(), previous);
            }
            self.skip(&name, "the value has the wrong type");
        }
    }
}

fn find_library(
    source: &Path,
    named: Option<PathBuf>,
    existing_library: &Path,
) -> Option<LibrarySource> {
    let path = named.unwrap_or_else(|| source.join(LIBRARY_FILE));
    if !path.is_file() {
        return None;
    }
    let entries = load_library(&path).ok()?.entries.len();
    let kept_existing =
        load_library(existing_library).is_ok_and(|library| !library.entries.is_empty());
    Some(LibrarySource {
        path,
        entries,
        kept_existing,
    })
}

/// What applying changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportOutcome {
    pub settings_saved: bool,
    pub api_hash_stored: bool,
    pub library_copied: bool,
    pub archive_root_set: bool,
}

/// Writes the plan: the settings, `api_hash` into the credential store, the library when
/// homedeck has none, and the archive folder.
pub fn apply_import(paths: &AppPaths, plan: &ImportPlan) -> Result<ImportOutcome> {
    let mut outcome = ImportOutcome::default();
    settings::save(paths, &plan.settings)?;
    outcome.settings_saved = true;
    if let Some(hash) = &plan.api_hash {
        crate::credential::store_api_hash(hash.expose())?;
        outcome.api_hash_stored = true;
    }
    if let Some(library) = plan
        .library
        .as_ref()
        .filter(|library| !library.kept_existing)
    {
        let target = crate::paths::library_path(paths);
        let bytes = std::fs::read(&library.path).map_err(|source| TelegramError::Io {
            action: "read",
            path: library.path.clone(),
            source,
        })?;
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder).map_err(|source| TelegramError::Io {
                action: "create",
                path: folder.to_path_buf(),
                source,
            })?;
        }
        homedeck_chats::fileio::atomic_write(&target, &bytes)?;
        outcome.library_copied = true;
    }
    if let Some(root) = &plan.archive_root {
        archive_settings::save(
            paths.settings_dir(),
            &ArchiveSettings {
                archive_root: Some(root.clone()),
                use_demo: false,
            },
        )?;
        outcome.archive_root_set = true;
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests;
