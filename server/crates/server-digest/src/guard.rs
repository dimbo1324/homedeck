//! What may not reach a published digest: @mentions, phone numbers, and a run of eight
//! words copied from a private chat.

use std::collections::HashSet;
use std::sync::OnceLock;

use regex::Regex;

const RUN_WORDS: usize = 8;

fn mention() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    // A constant, valid pattern: compiling it cannot fail.
    PATTERN.get_or_init(|| Regex::new(r"@[A-Za-z0-9_]{3,}").expect("constant pattern"))
}

fn phone_like() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    // A constant, valid pattern: compiling it cannot fail.
    PATTERN.get_or_init(|| Regex::new(r"\+?\d[\d\s().\-]{6,}\d").expect("constant pattern"))
}

pub(crate) fn clip(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

/// Removes @mentions and anything with nine or more digits (a telephone number); a date or a
/// price has fewer and stays.
pub(crate) fn scrub(text: &str) -> String {
    let without_mentions = mention().replace_all(text, "");
    let without_phones =
        phone_like().replace_all(&without_mentions, |caps: &regex::Captures<'_>| {
            let found = &caps[0];
            if found.chars().filter(char::is_ascii_digit).count() >= 9 {
                String::new()
            } else {
                found.to_string()
            }
        });
    without_phones
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn words(text: &str) -> Vec<String> {
    knowledge_core::text::search_key(text)
        .split_whitespace()
        .map(|word| {
            word.trim_matches(|c: char| !c.is_alphanumeric())
                .to_string()
        })
        .filter(|word| !word.is_empty())
        .collect()
}

/// Every run of [`RUN_WORDS`] consecutive words of a text.
pub(crate) fn grams(text: &str) -> HashSet<String> {
    words(text)
        .windows(RUN_WORDS)
        .map(|window| window.join(" "))
        .collect()
}

pub(crate) fn copies_from(text: &str, private_grams: &HashSet<String>) -> bool {
    !private_grams.is_empty() && grams(text).iter().any(|gram| private_grams.contains(gram))
}

#[cfg(test)]
mod tests;
