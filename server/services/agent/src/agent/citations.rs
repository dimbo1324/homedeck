//! The markers `[c:<chat_id>:<msg_id>]` in an answer, and which of them a tool really returned
//! in the conversation. A verified marker becomes a numbered `[n]` that points at a citation;
//! one no tool returned becomes `[?]` and is reported, never linked.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use regex::{Captures, Regex};

fn pattern() -> &'static Regex {
    static MARKER: OnceLock<Regex> = OnceLock::new();
    // A constant pattern.
    MARKER.get_or_init(|| Regex::new(r"\[c:(-?\d+):(\d+)\]").expect("a fixed pattern"))
}

pub(super) struct Processed {
    pub text: String,
    /// Verified messages in the order of their numbers: `order[0]` is `[1]`.
    pub order: Vec<(i64, i64)>,
    /// The markers that no tool returned, as the model wrote them.
    pub unverified: Vec<String>,
}

pub(super) fn process(answer: &str, returned: &HashSet<(i64, i64)>) -> Processed {
    let mut numbers: HashMap<(i64, i64), usize> = HashMap::new();
    let mut order: Vec<(i64, i64)> = Vec::new();
    let mut unverified: Vec<String> = Vec::new();
    let text = pattern()
        .replace_all(answer, |found: &Captures<'_>| {
            let key = match (found[1].parse::<i64>(), found[2].parse::<i64>()) {
                (Ok(chat_id), Ok(msg_id)) if returned.contains(&(chat_id, msg_id)) => {
                    Some((chat_id, msg_id))
                }
                _ => None,
            };
            match key {
                Some(key) => {
                    let number = *numbers.entry(key).or_insert_with(|| {
                        order.push(key);
                        order.len()
                    });
                    format!("[{number}]")
                }
                None => {
                    let marker = found[0].to_string();
                    if !unverified.contains(&marker) {
                        unverified.push(marker);
                    }
                    "[?]".to_string()
                }
            }
        })
        .into_owned();
    Processed {
        text,
        order,
        unverified,
    }
}

#[cfg(test)]
mod tests;
