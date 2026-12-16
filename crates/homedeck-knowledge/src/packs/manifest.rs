use std::io::Read;
use std::path::Path;

use homedeck_chats::UtcSeconds;
use toml_edit::{Array, DocumentMut, InlineTable, Item, Value};

use super::{KIND_TELEGRAM_ARCHIVE, MANIFEST_FILE, PacksError, Result, SCHEMA, checked_id};

const MAX_TITLE_CHARS: usize = 200;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_CHATS: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackChat {
    pub chat_id: i64,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackManifest {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub created_at: UtcSeconds,
    pub since: UtcSeconds,
    /// Exclusive.
    pub until: UtcSeconds,
    pub chats: Vec<PackChat>,
    pub records: u64,
    pub bytes: u64,
}

fn bad(text: &str) -> PacksError {
    PacksError::Manifest(text.to_string())
}

fn time(text: Option<&str>, name: &str) -> Result<UtcSeconds> {
    text.and_then(UtcSeconds::parse)
        .ok_or_else(|| PacksError::Manifest(format!("{name} is not a date")))
}

impl PackManifest {
    pub fn to_toml(&self) -> String {
        let mut doc = DocumentMut::new();
        doc["schema"] = toml_edit::value(SCHEMA);
        doc["id"] = toml_edit::value(self.id.as_str());
        doc["title"] = toml_edit::value(self.title.as_str());
        doc["kind"] = toml_edit::value(self.kind.as_str());
        doc["created_at"] = toml_edit::value(self.created_at.format_z());
        let mut period = InlineTable::new();
        period.insert("since", self.since.format_z().into());
        period.insert("until", self.until.format_z().into());
        doc["period"] = Item::Value(Value::InlineTable(period));
        let chats: Array = self
            .chats
            .iter()
            .map(|chat| {
                let mut table = InlineTable::new();
                table.insert("chat_id", chat.chat_id.into());
                table.insert("title", chat.title.as_str().into());
                Value::InlineTable(table)
            })
            .collect();
        doc["chats"] = Item::Value(Value::Array(chats));
        doc["records"] = toml_edit::value(i64::try_from(self.records).unwrap_or(i64::MAX));
        doc["bytes"] = toml_edit::value(i64::try_from(self.bytes).unwrap_or(i64::MAX));
        doc.to_string()
    }

    pub fn parse(text: &str) -> Result<Self> {
        let doc: DocumentMut = text.parse().map_err(|error: toml_edit::TomlError| {
            PacksError::Manifest(error.message().to_string())
        })?;
        let schema = doc
            .get("schema")
            .and_then(Item::as_integer)
            .ok_or_else(|| bad("schema is missing"))?;
        if schema != SCHEMA {
            return Err(PacksError::UnsupportedSchema(schema));
        }
        let text_of = |key: &str| doc.get(key).and_then(Item::as_str);
        let id = checked_id(text_of("id").ok_or_else(|| bad("id is missing"))?)?.to_string();
        let title = text_of("title").unwrap_or_default().trim().to_string();
        if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
            return Err(bad("title is 1 to 200 characters"));
        }
        let period = doc.get("period").and_then(Item::as_table_like);
        let bound = |key: &str| period.and_then(|p| p.get(key)).and_then(Item::as_str);
        let chats: Vec<PackChat> = doc
            .get("chats")
            .and_then(Item::as_array)
            .into_iter()
            .flatten()
            .take(MAX_CHATS)
            .filter_map(|item| {
                let table = item.as_inline_table()?;
                Some(PackChat {
                    chat_id: table.get("chat_id")?.as_integer()?,
                    title: table.get("title")?.as_str()?.to_string(),
                })
            })
            .collect();
        let count = |key: &str| {
            doc.get(key)
                .and_then(Item::as_integer)
                .and_then(|n| u64::try_from(n).ok())
                .ok_or_else(|| PacksError::Manifest(format!("{key} is not a count")))
        };
        let (since, until) = (
            time(bound("since"), "since")?,
            time(bound("until"), "until")?,
        );
        if since >= until {
            return Err(bad("the period ends before it begins"));
        }
        Ok(Self {
            id,
            title,
            kind: text_of("kind").unwrap_or(KIND_TELEGRAM_ARCHIVE).to_string(),
            created_at: time(text_of("created_at"), "created_at")?,
            since,
            until,
            chats,
            records: count("records")?,
            bytes: count("bytes")?,
        })
    }
}

/// The manifest of the pack folder `dir`.
pub fn read_manifest(dir: &Path) -> Result<PackManifest> {
    let path = dir.join(MANIFEST_FILE);
    let read = |source| PacksError::io("read", &path, source);
    let mut text = String::new();
    std::fs::File::open(&path)
        .map_err(read)?
        .take(MAX_MANIFEST_BYTES)
        .read_to_string(&mut text)
        .map_err(|source| PacksError::io("read", &path, source))?;
    PackManifest::parse(&text)
}
