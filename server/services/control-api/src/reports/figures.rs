//! Daily figures of every process, added up from the `finished` lines of the logs (Q72 item 5).
//!
//! Parsing and adding up only: no I/O. Of a line this module keeps the process, the outcome,
//! the duration, a few counts and the fields named in [`LABELLED`]; nothing else of a line ever
//! leaves it, so no text, name, path or identifier of a chat can reach the table.
//!
//! Percentiles are estimated from fixed duration buckets ([`BUCKET_BOUNDS_MS`]) instead of every
//! value: a bucket's upper bound is returned, capped at the slowest run seen, so an estimate is
//! never lower than the truth and is higher by less than one bucket's width. Buckets add up
//! across days and services, which a stored percentile would not.

use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Map, Value};

pub(crate) const BUCKET_BOUNDS_MS: [u64; 15] = [
    10, 25, 50, 100, 250, 500, 1_000, 2_500, 5_000, 10_000, 30_000, 60_000, 300_000, 900_000,
    3_600_000,
];
pub(crate) const BUCKETS: usize = BUCKET_BOUNDS_MS.len() + 1;

const OUTCOMES: [&str; 5] = ["ok", "skipped", "retry", "failed", "unfinished"];
const NAME_MAX: usize = 64;
const LABEL_VALUE_MAX: usize = 40;
const ERROR_KIND_MAX: usize = 48;
const ERROR_KIND_WORDS: usize = 5;
const ERROR_WORD_MAX: usize = 24;

/// The only fields of a line, besides the process, outcome and counts, that reach the table:
/// per process, `(field of the line, key in the label)`. Each holds a fixed word of the code
/// (a tool, a command, an alias), never something a person wrote.
pub(crate) const LABELLED: &[(&str, &[(&str, &str)])] = &[
    ("tools.call", &[("tool", "tool")]),
    (
        "bot.command",
        &[("kind", "kind"), ("name", "name"), ("preset", "preset")],
    ),
    ("llm.chat", &[("alias", "alias"), ("model", "model")]),
    ("control.job", &[("job", "job")]),
    ("control.report", &[("kind", "kind")]),
    ("control.alert", &[("alert", "alert")]),
    ("http.request", &[("route", "route")]),
];

pub(crate) fn bucket_of(elapsed_ms: u64) -> usize {
    BUCKET_BOUNDS_MS
        .iter()
        .position(|bound| elapsed_ms <= *bound)
        .unwrap_or(BUCKET_BOUNDS_MS.len())
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Key {
    pub(crate) day: String,
    pub(crate) service: String,
    pub(crate) process: String,
    pub(crate) label: String,
    pub(crate) outcome: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Sums {
    pub(crate) count: i64,
    pub(crate) total_ms: i64,
    pub(crate) max_ms: i64,
    pub(crate) buckets: [i64; BUCKETS],
    pub(crate) tokens_in: i64,
    pub(crate) tokens_out: i64,
    pub(crate) events: i64,
    pub(crate) bytes: i64,
    pub(crate) chars: i64,
    pub(crate) row_count: i64,
}

impl Sums {
    pub(crate) fn add(&mut self, other: &Sums) {
        self.count = self.count.saturating_add(other.count);
        self.total_ms = self.total_ms.saturating_add(other.total_ms);
        self.max_ms = self.max_ms.max(other.max_ms);
        for (mine, theirs) in self.buckets.iter_mut().zip(other.buckets.iter()) {
            *mine = mine.saturating_add(*theirs);
        }
        self.tokens_in = self.tokens_in.saturating_add(other.tokens_in);
        self.tokens_out = self.tokens_out.saturating_add(other.tokens_out);
        self.events = self.events.saturating_add(other.events);
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.chars = self.chars.saturating_add(other.chars);
        self.row_count = self.row_count.saturating_add(other.row_count);
    }

    /// The `p`-th quantile (0 to 1) of the durations, from the buckets; 0 when nothing ran.
    pub(crate) fn percentile_ms(&self, p: f64) -> u64 {
        let total: i64 = self.buckets.iter().sum();
        if total <= 0 {
            return 0;
        }
        let rank = ((p.clamp(0.0, 1.0) * total as f64).ceil() as i64).max(1);
        let slowest = u64::try_from(self.max_ms).unwrap_or(0);
        let mut seen = 0_i64;
        for (index, runs) in self.buckets.iter().enumerate() {
            seen = seen.saturating_add(*runs);
            if seen >= rank {
                return match BUCKET_BOUNDS_MS.get(index) {
                    Some(bound) => (*bound).min(slowest),
                    None => slowest,
                };
            }
        }
        slowest
    }

    pub(crate) fn mean_ms(&self) -> u64 {
        if self.count <= 0 {
            return 0;
        }
        u64::try_from(self.total_ms / self.count).unwrap_or(0)
    }
}

#[derive(Debug, Default)]
pub(crate) struct FigureBook {
    entries: BTreeMap<Key, Sums>,
}

impl FigureBook {
    /// Counts one log line if it is a `finished` line of a process; false for any other.
    pub(crate) fn add_line(&mut self, service: &str, at: Timestamp, text: &[u8]) -> bool {
        let Some((key, sums)) = parse(service, at, text) else {
            return false;
        };
        self.entries.entry(key).or_default().add(&sums);
        true
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn runs(&self) -> i64 {
        self.entries.values().map(|sums| sums.count).sum()
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&Key, &Sums)> {
        self.entries.iter()
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn valid_name(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= NAME_MAX
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn count_field(object: &Map<String, Value>, field: &str) -> i64 {
    object
        .get(field)
        .and_then(Value::as_u64)
        .map_or(0, |value| i64::try_from(value).unwrap_or(i64::MAX))
}

fn elapsed_ms(object: &Map<String, Value>) -> u64 {
    object
        .get("elapsed_ms")
        .and_then(|value| {
            value.as_u64().or_else(|| {
                value
                    .as_f64()
                    .filter(|number| number.is_finite() && *number >= 0.0)
                    .map(|number| number as u64)
            })
        })
        .unwrap_or(0)
}

/// A label's value: a short word of ASCII letters, digits and `_-.:/{}`; anything else becomes `_`.
fn clean_value(text: &str) -> Option<String> {
    let cleaned: String = text
        .chars()
        .take(LABEL_VALUE_MAX)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':' | '/' | '{' | '}') {
                c
            } else {
                '_'
            }
        })
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// The kind of an error from its text: the words before the first `:` or `(`, lowercased, at
/// most five, each cut short, digit runs replaced by `#`, joined by `_`. `LiteLLM answered 502
/// for alias smart-cloud` becomes `litellm_answered_#_for_alias`.
pub(crate) fn error_kind(text: &str) -> Option<String> {
    let head = text.split([':', '(', '\n']).next().unwrap_or_default();
    let words: Vec<String> = head
        .split_whitespace()
        .map(word_kind)
        .filter(|word| !word.is_empty())
        .take(ERROR_KIND_WORDS)
        .collect();
    if words.is_empty() {
        return None;
    }
    let joined: String = words.join("_").chars().take(ERROR_KIND_MAX).collect();
    Some(joined)
}

fn word_kind(word: &str) -> String {
    let mut out = String::new();
    let mut in_digits = false;
    for c in word.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_digit() {
            if !in_digits {
                out.push('#');
            }
            in_digits = true;
            continue;
        }
        in_digits = false;
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '/') {
            out.push(c);
        }
        if out.chars().count() >= ERROR_WORD_MAX {
            break;
        }
    }
    out
}

fn label(process: &str, object: &Map<String, Value>, outcome: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some((_, fields)) = LABELLED.iter().find(|(name, _)| *name == process) {
        for (field, key) in *fields {
            if let Some(value) = object
                .get(*field)
                .and_then(Value::as_str)
                .and_then(clean_value)
            {
                parts.push(format!("{key}={value}"));
            }
        }
    }
    if matches!(outcome, "failed" | "retry")
        && let Some(kind) = object
            .get("error")
            .and_then(Value::as_str)
            .and_then(error_kind)
    {
        parts.push(format!("error={kind}"));
    }
    parts.join(" ")
}

/// What one `finished` line adds to the figures. `service` is the container the line came from
/// (a line's own `service` field can be overwritten by a process's field of that name). `at` is the instant Docker stamped the line
/// with, which is also what the archive's window is cut by, so its UTC day is the line's day.
pub(crate) fn parse(service: &str, at: Timestamp, text: &[u8]) -> Option<(Key, Sums)> {
    if text.first() != Some(&b'{') || !contains(text, b"finished") {
        return None;
    }
    let object: Map<String, Value> = serde_json::from_slice(text).ok()?;
    if object.get("msg")?.as_str()? != "finished" {
        return None;
    }
    let process = object.get("process")?.as_str()?;
    let outcome = object.get("outcome")?.as_str()?;
    if !valid_name(process) || !OUTCOMES.contains(&outcome) {
        return None;
    }
    if !valid_name(service) {
        return None;
    }
    let elapsed = elapsed_ms(&object);
    let mut sums = Sums {
        count: 1,
        total_ms: i64::try_from(elapsed).unwrap_or(i64::MAX),
        max_ms: i64::try_from(elapsed).unwrap_or(i64::MAX),
        tokens_in: count_field(&object, "prompt_tokens"),
        tokens_out: count_field(&object, "completion_tokens"),
        events: count_field(&object, "events"),
        bytes: count_field(&object, "bytes"),
        chars: count_field(&object, "chars"),
        row_count: count_field(&object, "rows"),
        ..Sums::default()
    };
    sums.buckets[bucket_of(elapsed)] = 1;
    let key = Key {
        day: at.to_zoned(TimeZone::UTC).date().to_string(),
        service: service.to_string(),
        process: process.to_string(),
        label: label(process, &object, outcome),
        outcome: outcome.to_string(),
    };
    Some((key, sums))
}

/// The value of `key` in a label (`tool=search_messages error=timeout`).
pub(crate) fn label_value<'a>(label: &'a str, key: &str) -> Option<&'a str> {
    label
        .split(' ')
        .find_map(|part| part.strip_prefix(key)?.strip_prefix('='))
}

#[cfg(test)]
mod tests;
