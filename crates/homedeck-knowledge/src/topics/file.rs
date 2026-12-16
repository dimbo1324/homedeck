//! Reading and editing `topics.toml` without losing what a person wrote in it: comments,
//! blank lines and the order of the topics stay where they are.

use std::path::{Path, PathBuf};

use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, Value};

use super::{TopicDef, TopicsError, topics_path, valid_id};

const TOPIC: &str = "topic";

pub(super) fn parse(text: &str) -> Result<Vec<TopicDef>, TopicsError> {
    let doc: DocumentMut = text
        .parse()
        .map_err(|error: toml_edit::TomlError| TopicsError::Parse(error.message().to_string()))?;
    defs_of(&doc)
}

fn defs_of(doc: &DocumentMut) -> Result<Vec<TopicDef>, TopicsError> {
    let mut defs: Vec<TopicDef> = Vec::new();
    let Some(tables) = doc.get(TOPIC).and_then(Item::as_array_of_tables) else {
        return match doc.get(TOPIC) {
            None => Ok(defs),
            Some(_) => Err(TopicsError::Parse(
                "'topic' must be written as [[topic]]".to_string(),
            )),
        };
    };
    for table in tables {
        let id = text_of(table, "id");
        if !valid_id(&id) {
            return Err(TopicsError::BadId(id));
        }
        if defs.iter().any(|known| known.id == id) {
            return Err(TopicsError::Duplicate(id));
        }
        defs.push(TopicDef {
            title: match text_of(table, "title") {
                title if title.is_empty() => id.clone(),
                title => title,
            },
            id,
            include: list_of(table, "include"),
            phrases: list_of(table, "phrases"),
            exclude: list_of(table, "exclude"),
            chats: list_of(table, "chats"),
            min_len: table
                .get("min_len")
                .and_then(Item::as_integer)
                .map_or(0, |n| usize::try_from(n).unwrap_or(0)),
        });
    }
    Ok(defs)
}

fn text_of(table: &Table, key: &str) -> String {
    table
        .get(key)
        .and_then(Item::as_str)
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn list_of(table: &Table, key: &str) -> Vec<String> {
    table
        .get(key)
        .and_then(Item::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|word| word.trim().to_string())
        .filter(|word| !word.is_empty())
        .collect()
}

/// The file as a document that can be changed and written back.
#[derive(Debug, Clone)]
pub struct TopicsFile {
    path: PathBuf,
    doc: DocumentMut,
}

impl TopicsFile {
    /// A missing file is an empty one; it is created by [`save`](Self::save).
    pub fn open(settings_dir: &Path) -> Result<Self, TopicsError> {
        let path = topics_path(settings_dir);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(source) => return Err(TopicsError::Read { path, source }),
        };
        let doc: DocumentMut = text.parse().map_err(|error: toml_edit::TomlError| {
            TopicsError::Parse(error.message().to_string())
        })?;
        defs_of(&doc)?;
        Ok(Self { path, doc })
    }

    pub fn defs(&self) -> Result<Vec<TopicDef>, TopicsError> {
        defs_of(&self.doc)
    }

    /// Changes the topic with this id in place, or appends it.
    pub fn upsert(&mut self, def: &TopicDef) -> Result<(), TopicsError> {
        if !valid_id(&def.id) {
            return Err(TopicsError::BadId(def.id.clone()));
        }
        if self.doc.get(TOPIC).is_none() {
            self.doc[TOPIC] = Item::ArrayOfTables(ArrayOfTables::new());
        }
        let tables = self.tables()?;
        let found = tables
            .iter_mut()
            .find(|table| text_of(table, "id") == def.id);
        let table = match found {
            Some(table) => table,
            None => {
                tables.push(Table::new());
                let last = tables.len() - 1;
                tables.get_mut(last).ok_or_else(|| {
                    TopicsError::Parse("the new topic cannot be added".to_string())
                })?
            }
        };
        set_text(table, "id", &def.id);
        set_text(table, "title", &def.title);
        set_list(table, "include", &def.include);
        set_list(table, "phrases", &def.phrases);
        set_list(table, "exclude", &def.exclude);
        set_list(table, "chats", &def.chats);
        match i64::try_from(def.min_len) {
            Ok(0) if table.get("min_len").is_none() => {}
            Ok(length) => set_value(table, "min_len", Value::from(length)),
            Err(_) => return Err(TopicsError::Parse("min_len is too large".to_string())),
        }
        Ok(())
    }

    /// `true` when a topic had this id.
    pub fn remove(&mut self, id: &str) -> Result<bool, TopicsError> {
        let tables = self.tables()?;
        let Some(at) = tables.iter().position(|table| text_of(table, "id") == id) else {
            return Ok(false);
        };
        tables.remove(at);
        Ok(true)
    }

    pub fn save(&self) -> Result<(), TopicsError> {
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder).map_err(|source| TopicsError::Create {
                path: folder.to_path_buf(),
                source,
            })?;
        }
        Ok(homedeck_chats::fileio::atomic_write(
            &self.path,
            self.doc.to_string().as_bytes(),
        )?)
    }

    fn tables(&mut self) -> Result<&mut ArrayOfTables, TopicsError> {
        self.doc
            .get_mut(TOPIC)
            .and_then(Item::as_array_of_tables_mut)
            .ok_or_else(|| TopicsError::Parse("'topic' must be written as [[topic]]".to_string()))
    }
}

/// Puts `value` under `key`, keeping the comment and spacing the old value had.
fn set_value(table: &mut Table, key: &str, mut value: Value) {
    if let Some(old) = table.get(key).and_then(Item::as_value) {
        *value.decor_mut() = old.decor().clone();
    }
    table.insert(key, Item::Value(value));
}

fn set_text(table: &mut Table, key: &str, text: &str) {
    if text_of(table, key) != text || table.get(key).is_none() {
        set_value(table, key, Value::from(text));
    }
}

fn set_list(table: &mut Table, key: &str, words: &[String]) {
    if list_of(table, key) == words {
        return;
    }
    if words.is_empty() && table.get(key).is_none() {
        return;
    }
    if let Some(array) = table.get_mut(key).and_then(Item::as_array_mut) {
        array.clear();
        array.extend(words.iter().map(String::as_str));
        return;
    }
    set_value(table, key, Value::Array(words.iter().collect::<Array>()));
}
