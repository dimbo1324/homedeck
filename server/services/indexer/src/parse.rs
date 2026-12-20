//! One archive line to a record plus the optional fields of the server's stage 4 (spec §5.2)
//! that `homedeck-chats` does not model: `views`, `forwards`, `reactions` and `urls`.
//!
//! A line that does not parse, and a record kind this build does not know, are `None`: the
//! archive may be newer than the indexer, and that must never stop an indexing pass.

use homedeck_chats::Record;
use homedeck_chats::record::read::record_from_value;
use serde_json::Value;

const MAX_HIDDEN_URLS: usize = 100;

#[derive(Debug, Default)]
pub(crate) struct Extras {
    pub(crate) views: Option<i32>,
    pub(crate) forwards: Option<i32>,
    pub(crate) reactions: Option<Value>,
    pub(crate) reactions_total: Option<i32>,
    /// Links hidden behind text (`text_url` entities) that are not in the text itself.
    pub(crate) urls: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct Parsed {
    pub(crate) record: Record,
    pub(crate) extras: Extras,
}

/// Postgres text and jsonb cannot hold NUL.
pub(crate) fn clean(text: &str) -> String {
    if text.contains('\0') {
        text.replace('\0', "")
    } else {
        text.to_string()
    }
}

fn clean_value(value: &mut Value) {
    match value {
        Value::String(text) => {
            if text.contains('\0') {
                *text = text.replace('\0', "");
            }
        }
        Value::Array(items) => items.iter_mut().for_each(clean_value),
        Value::Object(fields) => fields.values_mut().for_each(clean_value),
        _ => {}
    }
}

fn int32(value: Option<&Value>) -> Option<i32> {
    i32::try_from(value?.as_i64()?).ok()
}

fn reactions_total(reactions: &Value) -> Option<i32> {
    if let Some(total) = int32(reactions.get("total")) {
        return Some(total);
    }
    let sum: i64 = reactions
        .get("top")?
        .as_array()?
        .iter()
        .filter_map(|pair| pair.as_array()?.get(1)?.as_i64())
        .sum();
    i32::try_from(sum).ok()
}

fn extras(value: &Value) -> Extras {
    let reactions = value
        .get("reactions")
        .filter(|reactions| reactions.is_object())
        .cloned()
        .map(|mut reactions| {
            clean_value(&mut reactions);
            reactions
        });
    let urls = value
        .get("urls")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|url| clean(url.trim()))
                .filter(|url| !url.is_empty())
                .take(MAX_HIDDEN_URLS)
                .collect()
        })
        .unwrap_or_default();
    Extras {
        views: int32(value.get("views")),
        forwards: int32(value.get("forwards")),
        reactions_total: reactions.as_ref().and_then(reactions_total),
        reactions,
        urls,
    }
}

pub(crate) fn parse_line(line: &[u8]) -> Option<Parsed> {
    let line = line.trim_ascii();
    if line.is_empty() {
        return None;
    }
    let text = std::str::from_utf8(line).ok()?;
    let value: Value = serde_json::from_str(text).ok()?;
    let record = record_from_value(&value)?;
    let extras = match record {
        Record::Message(_) => extras(&value),
        _ => Extras::default(),
    };
    Some(Parsed { record, extras })
}

#[cfg(test)]
mod tests;
