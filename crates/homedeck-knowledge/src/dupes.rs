//! Duplicate fingerprints (guide §9.7): the same advertisement posted in several chats.
//!
//! The key is a 64-bit hash of the search key with every digit written as `0` and every link as
//! `<url>`, so a changed price, phone number or tracking address does not make a new text. Only
//! a text longer than [`MIN_DUP_CHARS`] gets one: a short phrase such as "thanks" repeats
//! without being a copy.

use std::sync::OnceLock;

use regex::Regex;

use crate::hash::fnv64;

pub const MIN_DUP_CHARS: usize = 40;
const URL_MARK: &str = "<url>";

fn link() -> &'static Regex {
    static LINK: OnceLock<Regex> = OnceLock::new();
    // A constant pattern; the tests below compile and use it.
    LINK.get_or_init(|| Regex::new(r"(?:https?://|www\.|t\.me/)\S*").expect("a fixed pattern"))
}

/// The key of a text, given its search key. `None` for a text too short to be a copy.
pub fn dup_key(search_key: &str) -> Option<i64> {
    let linkless = link().replace_all(search_key, URL_MARK);
    let normalized: String = linkless
        .chars()
        .map(|c| if c.is_numeric() { '0' } else { c })
        .collect();
    (normalized.chars().count() > MIN_DUP_CHARS)
        .then(|| i64::from_ne_bytes(fnv64(normalized.as_bytes()).to_ne_bytes()))
}

#[cfg(test)]
mod tests {
    use homedeck_chats::textnorm::search_key;

    use super::*;

    fn key(text: &str) -> Option<i64> {
        dup_key(&search_key(text))
    }

    #[test]
    fn digits_and_links_do_not_make_a_new_text() {
        let a = key("Selling a bicycle in good condition, call 099 123 456, https://a.example/x?1");
        let b = key("Selling a bicycle in good condition, call 098 765 432, https://b.example/y?2");
        assert!(a.is_some());
        assert_eq!(a, b);
        assert_ne!(
            a,
            key("Selling a motorbike in good condition, call 099 123 456, https://a.example")
        );
    }

    #[test]
    fn a_short_text_has_no_key() {
        assert_eq!(key("thanks a lot, see you tomorrow"), None);
        assert_eq!(key(&"x".repeat(MIN_DUP_CHARS)), None);
        assert!(key(&"x".repeat(MIN_DUP_CHARS + 1)).is_some());
    }

    #[test]
    fn case_and_accents_do_not_matter() {
        assert_eq!(
            key("ITA\u{da} opens an account WITHOUT a residence card for everybody"),
            key("itau opens an account without a residence card for everybody")
        );
    }
}
