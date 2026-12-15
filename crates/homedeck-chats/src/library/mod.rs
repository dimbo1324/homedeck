//! The library of tracked chats, `chats.toml`: reading, comparing, watching, editing.
//!
//! A reference may be an invite link, which is a join secret, so every message shows it
//! through [`display_ref`] and never quotes a line of the file.

mod edit;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use toml_edit::{Document, Item, Table, TableLike};

pub use edit::{add_entry, remove_entry, rename, set_enabled};

use crate::refs::{display_ref, identity_of};
use crate::textnorm::{fold, trim_python_space};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct LibraryError(pub String);

pub type LibraryResult<T> = std::result::Result<T, LibraryError>;

fn invalid<T>(message: impl Into<String>) -> LibraryResult<T> {
    Err(LibraryError(message.into()))
}

#[derive(Clone, PartialEq, Eq)]
pub struct ChatEntry {
    /// As written in the file. May hold an invite hash: show it with [`display_ref`].
    pub reference: String,
    pub name: Option<String>,
    pub enabled: bool,
}

impl std::fmt::Debug for ChatEntry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ChatEntry")
            .field("reference", &display_ref(&self.reference, false))
            .field("name", &self.name)
            .field("enabled", &self.enabled)
            .finish()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Library {
    pub entries: Vec<ChatEntry>,
}

impl Library {
    pub fn enabled_entries(&self) -> impl Iterator<Item = &ChatEntry> {
        self.entries.iter().filter(|entry| entry.enabled)
    }

    pub fn find(&self, name_or_ref: &str) -> Option<&ChatEntry> {
        self.position(name_or_ref).map(|index| &self.entries[index])
    }

    /// By reference (exact, then the same chat or the same text in any case or Unicode form),
    /// then by name ignoring case and Unicode form.
    fn position(&self, name_or_ref: &str) -> Option<usize> {
        let needle = trim_python_space(name_or_ref);
        if needle.is_empty() {
            return None;
        }
        let identity = identity_of(needle);
        let folded = fold(needle);
        let first = |test: &dyn Fn(&ChatEntry) -> bool| self.entries.iter().position(test);
        first(&|entry| entry.reference == needle)
            .or_else(|| {
                first(&|entry| {
                    identity_of(&entry.reference) == identity || fold(&entry.reference) == folded
                })
            })
            .or_else(|| first(&|entry| entry.name.as_deref().is_some_and(|n| fold(n) == folded)))
    }
}

/// What a running collector has to do after the file changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryChange {
    pub added: Vec<ChatEntry>,
    pub removed: Vec<ChatEntry>,
    pub disabled: Vec<ChatEntry>,
    pub enabled: Vec<ChatEntry>,
    pub renamed: Vec<ChatEntry>,
}

impl LibraryChange {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

pub fn diff_libraries(old: &Library, new: &Library) -> LibraryChange {
    fn same<'a>(library: &'a Library, entry: &ChatEntry) -> Option<&'a ChatEntry> {
        library
            .entries
            .iter()
            .find(|other| other.reference == entry.reference)
    }
    let mut change = LibraryChange::default();
    for entry in &new.entries {
        let Some(before) = same(old, entry) else {
            if entry.enabled {
                change.added.push(entry.clone());
            }
            continue;
        };
        if before.enabled && !entry.enabled {
            change.disabled.push(entry.clone());
        } else if entry.enabled && !before.enabled {
            change.enabled.push(entry.clone());
        }
        if before.name != entry.name {
            change.renamed.push(entry.clone());
        }
    }
    change.removed = old
        .entries
        .iter()
        .filter(|entry| entry.enabled && same(new, entry).is_none())
        .cloned()
        .collect();
    change
}

fn text_field(table: &dyn TableLike, key: &str, label: &str) -> LibraryResult<Option<String>> {
    let Some(item) = table.get(key) else {
        return Ok(None);
    };
    match item.as_str().map(trim_python_space) {
        Some(text) if !text.is_empty() => Ok(Some(text.to_string())),
        _ => invalid(format!("{label}: '{key}' must be a non-empty string")),
    }
}

fn unknown_keys(table: &dyn TableLike, known: &[&str]) -> Option<String> {
    let unknown: BTreeSet<&str> = table
        .iter()
        .map(|(key, _)| key)
        .filter(|key| !known.contains(key))
        .collect();
    let names: Vec<&str> = unknown.into_iter().collect();
    (!names.is_empty()).then(|| names.join(", "))
}

fn parse_entry(number: usize, table: &dyn TableLike) -> LibraryResult<ChatEntry> {
    let mut label = format!("chat entry #{number}");
    if let Some(reference) = table.get("ref").and_then(Item::as_str)
        && !trim_python_space(reference).is_empty()
    {
        label = format!("{label} ({})", display_ref(reference, false));
    }
    if let Some(names) = unknown_keys(table, &["ref", "name", "enabled"]) {
        return invalid(format!("{label}: unknown key(s) {names}"));
    }
    let Some(reference) = text_field(table, "ref", &label)? else {
        return invalid(format!("{label}: 'ref' must be a non-empty string"));
    };
    let name = text_field(table, "name", &label)?;
    let enabled = match table.get("enabled").map(Item::as_bool) {
        None => true,
        Some(Some(enabled)) => enabled,
        Some(None) => return invalid(format!("{label}: 'enabled' must be true or false")),
    };
    Ok(ChatEntry {
        reference,
        name,
        enabled,
    })
}

fn chat_tables(root: &Table) -> LibraryResult<Vec<&dyn TableLike>> {
    match root.get("chat") {
        None => Ok(Vec::new()),
        Some(Item::ArrayOfTables(tables)) => {
            Ok(tables.iter().map(|table| table as &dyn TableLike).collect())
        }
        Some(Item::Value(toml_edit::Value::Array(array))) => array
            .iter()
            .enumerate()
            .map(|(index, value)| match value.as_inline_table() {
                Some(table) => Ok(table as &dyn TableLike),
                None => invalid(format!("chat entry #{}: expected a table", index + 1)),
            })
            .collect(),
        Some(_) => invalid("'chat' must be an array of tables ([[chat]])"),
    }
}

pub fn parse_library(text: &str) -> LibraryResult<Library> {
    let document = Document::parse(text).map_err(|error| {
        // `Display` of the error quotes the broken line, which may hold an invite link.
        let start = error.span().map_or(0, |span| span.start.min(text.len()));
        let line = text.as_bytes()[..start]
            .iter()
            .filter(|b| **b == b'\n')
            .count()
            + 1;
        LibraryError(format!("invalid TOML at line {line}"))
    })?;
    let root = document.as_table();
    if let Some(names) = unknown_keys(root, &["chat"]) {
        return invalid(format!("unknown top-level key(s) {names}"));
    }
    let mut entries = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, table) in chat_tables(root)?.into_iter().enumerate() {
        let entry = parse_entry(index + 1, table)?;
        if !seen.insert(identity_of(&entry.reference)) {
            return invalid(format!(
                "chat entry #{}: duplicate ref '{}'",
                index + 1,
                display_ref(&entry.reference, false)
            ));
        }
        entries.push(entry);
    }
    Ok(Library { entries })
}

/// The text of the file without a BOM; empty when there is no file.
fn read_text(path: &Path) -> LibraryResult<String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return invalid(format!("cannot read {}: {error}", path.display())),
    };
    let text = String::from_utf8(bytes)
        .map_err(|_| LibraryError(format!("{} is not valid UTF-8", path.display())))?;
    Ok(text.trim_start_matches('\u{feff}').to_string())
}

pub fn load_library(path: &Path) -> LibraryResult<Library> {
    parse_library(&read_text(path)?)
}

type Signature = Option<(SystemTime, u64)>;

/// Notices edits by time and size. A file that became broken or vanished keeps the last good
/// entries, so a half-saved edit never stops the collection.
#[derive(Debug)]
pub struct LibraryWatcher {
    path: PathBuf,
    current: Library,
    last_error: Option<String>,
    signature: Signature,
}

impl LibraryWatcher {
    pub fn open(path: impl Into<PathBuf>) -> LibraryResult<Self> {
        let path = path.into();
        let signature = signature(&path)?;
        Ok(Self {
            current: load_library(&path)?,
            path,
            last_error: None,
            signature,
        })
    }

    pub fn current(&self) -> &Library {
        &self.current
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn check(&mut self) -> Option<LibraryChange> {
        let outcome = self.reload();
        match outcome {
            Ok(change) => change.filter(|change| !change.is_empty()),
            Err(error) => {
                self.last_error = Some(error.0);
                None
            }
        }
    }

    fn reload(&mut self) -> LibraryResult<Option<LibraryChange>> {
        let found = signature(&self.path)?;
        if found == self.signature {
            return Ok(None);
        }
        self.signature = found;
        if found.is_none() {
            return invalid(format!(
                "{} disappeared; keeping the last known entries",
                self.path.display()
            ));
        }
        let new = load_library(&self.path)?;
        self.last_error = None;
        let change = diff_libraries(&self.current, &new);
        self.current = new;
        Ok(Some(change))
    }
}

fn signature(path: &Path) -> LibraryResult<Signature> {
    match fs::metadata(path) {
        Ok(meta) => Ok(Some((
            meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            meta.len(),
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => invalid(format!("cannot inspect {}: {error}", path.display())),
    }
}
