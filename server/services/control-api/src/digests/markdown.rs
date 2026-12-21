//! The digest's Markdown: reading its header, and reading an edited text back into items.
//!
//! The format is the one `server_common::digest_render::markdown` writes: `# title`,
//! `_period_`, then `## rubric` blocks of `**N. title**`, a body and `- link` lines.

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use server_common::api::DigestItemView;
use server_common::digest_render::{self, RUBRICS};

const DEFAULT_TITLE: &str = "Дайджест";
const MAX_TEXT_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct Header {
    pub(crate) title: String,
    pub(crate) period_label: String,
}

/// The title and period line of a digest, kept from its stored text so that re-rendering
/// after an edit does not change them; defaults for a digest without a readable header.
pub(crate) fn header_of(
    content_md: Option<&str>,
    from: Timestamp,
    to: Timestamp,
    zone: &TimeZone,
) -> Header {
    let text = content_md.unwrap_or_default();
    Header {
        title: title_of(text).unwrap_or_else(|| DEFAULT_TITLE.to_string()),
        period_label: period_of(text).unwrap_or_else(|| {
            let day = |at: Timestamp| at.to_zoned(zone.clone()).strftime("%Y-%m-%d").to_string();
            format!("{} – {}", day(from), day(to))
        }),
    }
}

/// The header of an edited text: what the owner deleted from it stays as it was.
pub(crate) fn edited_header(edited: &str, stored: Header) -> Header {
    Header {
        title: title_of(edited).unwrap_or(stored.title),
        period_label: period_of(edited).unwrap_or(stored.period_label),
    }
}

/// The lines before the first rubric or item: a body may hold lines that look like a header.
fn head(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .take_while(|line| !line.starts_with("## ") && parse_item_header(line).is_none())
}

pub(crate) fn title_of(text: &str) -> Option<String> {
    head(text)
        .find_map(|line| line.strip_prefix("# "))
        .map(|title| title.trim().to_string())
        .filter(|title| !title.is_empty())
}

fn period_of(text: &str) -> Option<String> {
    head(text)
        .find(|line| line.len() > 2 && line.starts_with('_') && line.ends_with('_'))
        .map(|line| line[1..line.len() - 1].trim().to_string())
}

pub(crate) fn render(header: &Header, items: &[DigestItemView]) -> String {
    digest_render::markdown(&header.title, &header.period_label, items)
}

#[derive(Debug)]
struct ParsedItem {
    no: u32,
    rubric: String,
    title: String,
    body_lines: Vec<String>,
    links: Vec<String>,
}

impl ParsedItem {
    fn body(&self) -> String {
        self.body_lines.join("\n").trim().to_string()
    }
}

fn parse_item_header(line: &str) -> Option<(u32, String)> {
    let inner = line.strip_prefix("**")?.strip_suffix("**")?;
    let (number, title) = inner.split_once(". ")?;
    let title = title.trim();
    (!title.is_empty()).then_some(())?;
    Some((number.trim().parse().ok()?, title.to_string()))
}

fn parse(text: &str) -> Result<Vec<ParsedItem>, String> {
    let mut items: Vec<ParsedItem> = Vec::new();
    let mut rubric = String::new();
    for raw in text.lines() {
        let line = raw.trim_end();
        if let Some(name) = line.strip_prefix("## ") {
            rubric = name.trim().to_string();
            continue;
        }
        if let Some((no, title)) = parse_item_header(line.trim()) {
            if items.iter().any(|item| item.no == no) {
                return Err(format!("item number {no} appears twice"));
            }
            items.push(ParsedItem {
                no,
                rubric: rubric.clone(),
                title,
                body_lines: Vec::new(),
                links: Vec::new(),
            });
            continue;
        }
        let Some(current) = items.last_mut() else {
            continue;
        };
        let trimmed = line.trim();
        match trimmed.strip_prefix("- ") {
            Some(link) if link.trim_start().starts_with("http") => {
                current.links.push(link.trim().to_string())
            }
            _ => current.body_lines.push(line.to_string()),
        }
    }
    if items.is_empty() {
        return Err("no items found: keep the `**N. Title**` lines of the digest".to_string());
    }
    if let Some(empty) = items.iter().find(|item| item.body().is_empty()) {
        return Err(format!("item {} has no text", empty.no));
    }
    Ok(items)
}

/// Applies an edited Markdown text to the stored items: an item present in the text is
/// updated, one missing from it is marked removed, one the stored list does not know is added.
/// Fields the digest builder stored beyond the ones shown are kept.
pub(crate) fn apply_edit(existing: &Value, edited: &str) -> Result<Value, String> {
    if edited.len() > MAX_TEXT_BYTES {
        return Err("the text is too long".to_string());
    }
    let parsed = parse(edited)?;
    let mut merged: Vec<Value> = existing.as_array().cloned().unwrap_or_default();
    for value in &mut merged {
        let Some(no) = value.get("no").and_then(Value::as_u64) else {
            continue;
        };
        let Some(object) = value.as_object_mut() else {
            continue;
        };
        match parsed.iter().find(|item| u64::from(item.no) == no) {
            Some(item) => {
                object.insert("rubric".to_string(), Value::String(rubric_or(&item.rubric)));
                object.insert("title".to_string(), Value::String(item.title.clone()));
                object.insert("body".to_string(), Value::String(item.body()));
                object.insert("links".to_string(), json!(item.links));
                object.insert("removed".to_string(), Value::Bool(false));
            }
            None => {
                object.insert("removed".to_string(), Value::Bool(true));
            }
        }
    }
    for item in &parsed {
        let known = merged
            .iter()
            .any(|value| value.get("no").and_then(Value::as_u64) == Some(u64::from(item.no)));
        if !known {
            merged.push(json!({
                "no": item.no,
                "rubric": rubric_or(&item.rubric),
                "title": item.title,
                "body": item.body(),
                "links": item.links,
                "score": 0.0,
                "removed": false,
            }));
        }
    }
    Ok(Value::Array(merged))
}

fn rubric_or(rubric: &str) -> String {
    if rubric.is_empty() {
        RUBRICS[0].to_string()
    } else {
        rubric.to_string()
    }
}

/// Marks item `no` removed in the stored array; `false` when there is no such item.
pub(crate) fn mark_removed(items: &mut Value, no: u32) -> bool {
    let Some(array) = items.as_array_mut() else {
        return false;
    };
    for value in array {
        if value.get("no").and_then(Value::as_u64) == Some(u64::from(no))
            && let Some(object) = value.as_object_mut()
        {
            object.insert("removed".to_string(), Value::Bool(true));
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests;
