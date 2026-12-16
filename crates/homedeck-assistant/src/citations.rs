//! The markers `[c:<chat_id>:<msg_id>]` in an answer, and which of them a tool really returned.

use std::collections::HashSet;
use std::sync::OnceLock;

use homedeck_ai::tools::SourceRef;
use regex::Regex;
use serde::Serialize;

fn marker() -> &'static Regex {
    static MARKER: OnceLock<Regex> = OnceLock::new();
    // A constant pattern; the tests below compile and use it.
    MARKER.get_or_init(|| Regex::new(homedeck_ai::tools::MARKER_PATTERN).expect("a fixed pattern"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Citation {
    pub source: SourceRef,
    pub verified: bool,
}

/// Every distinct marker in the text, in order of first appearance.
pub fn extract(text: &str) -> Vec<SourceRef> {
    let mut seen = HashSet::new();
    marker()
        .captures_iter(text)
        .filter_map(|found| {
            Some(SourceRef {
                chat_id: found[1].parse().ok()?,
                msg_id: found[2].parse().ok()?,
            })
        })
        .filter(|source| seen.insert(*source))
        .collect()
}

/// A marker is verified when a tool returned that very message in this conversation.
pub fn check(text: &str, returned: &HashSet<SourceRef>) -> Vec<Citation> {
    extract(text)
        .into_iter()
        .map(|source| Citation {
            source,
            verified: returned.contains(&source),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_are_found_once_each_in_order() {
        let text = "a [c:-1001:5] b [c:7:8] again [c:-1001:5] not [c:x:1] [c:1]";
        let found = extract(text);
        assert_eq!(
            found,
            [
                SourceRef {
                    chat_id: -1001,
                    msg_id: 5
                },
                SourceRef {
                    chat_id: 7,
                    msg_id: 8
                },
            ]
        );
    }

    #[test]
    fn only_a_returned_message_is_verified() {
        let returned = HashSet::from([SourceRef {
            chat_id: 1,
            msg_id: 2,
        }]);
        let checked = check("[c:1:2] and [c:1:3]", &returned);
        assert!(checked[0].verified && !checked[1].verified);
    }

    #[test]
    fn numbers_too_large_to_hold_are_ignored_not_a_panic() {
        assert!(extract("[c:99999999999999999999999:1]").is_empty());
    }
}
