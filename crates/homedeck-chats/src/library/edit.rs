//! Edits of `chats.toml` that keep comments, layout and line endings. The new text is
//! validated before the file is replaced, so a failed edit leaves the old file as it was.

use std::fs;
use std::path::Path;

use toml_edit::{DocumentMut, Item, Value};

use super::{ChatEntry, Library, LibraryError, LibraryResult, invalid, parse_library, read_text};
use crate::fileio::atomic_write;
use crate::refs::{display_ref, identity_of};
use crate::textnorm::trim_python_space;

fn save(path: &Path, text: &str, expected: &Library) -> LibraryResult<()> {
    if parse_library(text)? != *expected {
        return invalid(format!(
            "{} could not be edited safely and was left as it is",
            path.display()
        ));
    }
    if let Some(folder) = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
    {
        fs::create_dir_all(folder).map_err(|error| LibraryError(error.to_string()))?;
    }
    atomic_write(path, text.as_bytes()).map_err(|error| LibraryError(error.to_string()))
}

fn required_name(name: &str) -> LibraryResult<String> {
    match trim_python_space(name) {
        "" => invalid("the name must not be empty"),
        name => Ok(name.to_string()),
    }
}

pub fn add_entry(path: &Path, reference: &str, name: Option<&str>) -> LibraryResult<()> {
    let reference = trim_python_space(reference);
    if reference.is_empty() {
        return invalid("the reference must not be empty");
    }
    let name = name.map(required_name).transpose()?;
    let mut text = read_text(path)?;
    let mut library = parse_library(&text)?;
    let identity = identity_of(reference);
    if library
        .entries
        .iter()
        .any(|entry| identity_of(&entry.reference) == identity)
    {
        return invalid(format!(
            "'{}' is already in the library",
            display_ref(reference, false)
        ));
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    if !text.is_empty() && !text.ends_with('\n') {
        text.push_str(newline);
    }
    if text
        .lines()
        .last()
        .is_some_and(|line| !line.trim().is_empty())
    {
        text.push_str(newline);
    }
    let quoted = |value: &str| Value::from(value).to_string();
    text.push_str(&format!(
        "[[chat]]{newline}ref = {}{newline}",
        quoted(reference)
    ));
    if let Some(name) = &name {
        text.push_str(&format!("name = {}{newline}", quoted(name)));
    }
    library.entries.push(ChatEntry {
        reference: reference.to_string(),
        name,
        enabled: true,
    });
    save(path, &text, &library)
}

pub fn set_enabled(path: &Path, name_or_ref: &str, enabled: bool) -> LibraryResult<()> {
    edit(path, name_or_ref, "enabled", enabled.into(), |entry| {
        entry.enabled = enabled;
    })
}

pub fn rename(path: &Path, name_or_ref: &str, name: &str) -> LibraryResult<()> {
    let name = required_name(name)?;
    edit(path, name_or_ref, "name", name.as_str().into(), |entry| {
        entry.name = Some(name.clone());
    })
}

/// Drops one `[[chat]]` block. Messages already on disk are not touched: this only stops
/// the collector from watching the chat again.
pub fn remove_entry(path: &Path, name_or_ref: &str) -> LibraryResult<()> {
    let text = read_text(path)?;
    let mut library = parse_library(&text)?;
    let shown = display_ref(name_or_ref, false);
    let Some(index) = library.position(name_or_ref) else {
        return invalid(format!("no library entry matches '{shown}'"));
    };
    library.entries.remove(index);
    let mut document: DocumentMut = text
        .parse()
        .map_err(|_| LibraryError(format!("{} is not valid TOML", path.display())))?;
    let Some(tables) = document
        .get_mut("chat")
        .and_then(Item::as_array_of_tables_mut)
    else {
        return invalid(format!("cannot locate the [[chat]] block of '{shown}'"));
    };
    tables.remove(index);
    let mut edited = document.to_string();
    if text.contains("\r\n") {
        edited = edited.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    save(path, &edited, &library)
}

fn edit(
    path: &Path,
    name_or_ref: &str,
    key: &str,
    mut value: Value,
    apply: impl FnOnce(&mut ChatEntry),
) -> LibraryResult<()> {
    let text = read_text(path)?;
    let mut library = parse_library(&text)?;
    let shown = display_ref(name_or_ref, false);
    let Some(index) = library.position(name_or_ref) else {
        return invalid(format!("no library entry matches '{shown}'"));
    };
    apply(&mut library.entries[index]);
    let mut document: DocumentMut = text
        .parse()
        .map_err(|_| LibraryError(format!("{} is not valid TOML", path.display())))?;
    let Some(table) = document
        .get_mut("chat")
        .and_then(Item::as_array_of_tables_mut)
        .and_then(|tables| tables.get_mut(index))
    else {
        return invalid(format!("cannot locate the [[chat]] block of '{shown}'"));
    };
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            *value.decor_mut() = old.decor().clone();
            *old = value;
        }
        None => {
            table.insert(key, Item::Value(value));
        }
    }
    let mut edited = document.to_string();
    if text.contains("\r\n") {
        edited = edited.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    save(path, &edited, &library)
}
