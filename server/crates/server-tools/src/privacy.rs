//! What a piece of text goes through before it can reach a model or a tool's caller.
//!
//! Sender names never get here (the database has none): a sender is only ever the alias a
//! conversation gave to an id. What is left to do is the text itself: secrets out, phone
//! numbers and e-mails masked, a look-alike of a citation marker made harmless.

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::{Captures, Regex};

const LABEL_CHARS: usize = 80;

fn phone() -> &'static Regex {
    static PHONE: OnceLock<Regex> = OnceLock::new();
    // A constant pattern.
    PHONE.get_or_init(|| Regex::new(r"\+?\d[\d\s().\-]{6,}\d").expect("a fixed pattern"))
}

fn email() -> &'static Regex {
    static EMAIL: OnceLock<Regex> = OnceLock::new();
    // A constant pattern.
    EMAIL.get_or_init(|| Regex::new(r"[\w.+\-]+@[\w\-]+(?:\.[\w\-]+)+").expect("a fixed pattern"))
}

pub(crate) fn marker_pattern() -> &'static Regex {
    static MARKER: OnceLock<Regex> = OnceLock::new();
    // A constant pattern.
    MARKER.get_or_init(|| Regex::new(r"\[c:(-?\d+):(\d+)\]").expect("a fixed pattern"))
}

fn looks_like_a_date(text: &str) -> bool {
    let parts: Vec<&str> = text.split(['-', '.', '/', ' ']).collect();
    matches!(parts.first(), Some(first) if first.len() == 4 && first.chars().all(|c| c.is_ascii_digit()))
        && parts.len() >= 3
        && parts.iter().all(|part| part.len() <= 4)
}

fn mask_phones(text: &str) -> String {
    phone()
        .replace_all(text, |found: &Captures<'_>| {
            let whole = &found[0];
            let digits = whole.chars().filter(char::is_ascii_digit).count();
            if (9..=15).contains(&digits) && !looks_like_a_date(whole) {
                "<REDACTED:phone>".to_string()
            } else {
                whole.to_string()
            }
        })
        .into_owned()
}

/// Secrets redacted, phone numbers and e-mails masked, and a text that merely looks like a
/// citation marker turned into `(c:…)`, so that chat text can never pass for a citation.
/// Line breaks are kept: [`one_line`] folds them when a single line is wanted.
pub fn sanitize(text: &str) -> String {
    let redacted = homedeck_security::redact_secrets(text);
    let without_email = email().replace_all(&redacted, "<REDACTED:email>");
    let masked = mask_phones(&without_email);
    marker_pattern()
        .replace_all(&masked, "(c:$1:$2)")
        .replace("[c:", "(c:")
}

pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most `max_chars` characters; a cut text ends with `…`. The flag says whether it was cut.
pub fn clip(text: &str, max_chars: usize) -> (String, bool) {
    let mut chars = text.chars();
    let kept: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        (format!("{kept}…"), true)
    } else {
        (kept, false)
    }
}

/// A chat title or a similar short label.
pub fn label(text: &str) -> String {
    clip(&one_line(&sanitize(text)), LABEL_CHARS).0
}

/// The sanitised text of a message as one line, cut to `max_chars`.
pub fn line(text: &str, max_chars: usize) -> String {
    clip(&one_line(&sanitize(text)), max_chars).0
}

/// Senders as `u1`, `u2`, … in the order they first appeared: a counter, never a hash, so an
/// alias says nothing about the person.
#[derive(Debug, Clone, Default)]
pub struct Aliases {
    by_sender: HashMap<i64, u32>,
}

impl Aliases {
    pub fn from_pairs(pairs: impl IntoIterator<Item = (i64, u32)>) -> Self {
        Self {
            by_sender: pairs.into_iter().collect(),
        }
    }

    pub fn alias(&mut self, sender_id: i64) -> String {
        let next = u32::try_from(self.by_sender.len() + 1).unwrap_or(u32::MAX);
        let number = *self.by_sender.entry(sender_id).or_insert(next);
        format!("u{number}")
    }

    pub fn alias_of(&mut self, sender_id: Option<i64>) -> String {
        match sender_id {
            Some(id) => self.alias(id),
            None => "unknown".to_string(),
        }
    }

    pub fn pairs(&self) -> Vec<(i64, u32)> {
        let mut pairs: Vec<(i64, u32)> = self.by_sender.iter().map(|(s, n)| (*s, *n)).collect();
        pairs.sort_by_key(|(_, number)| *number);
        pairs
    }
}

#[cfg(test)]
mod tests;
