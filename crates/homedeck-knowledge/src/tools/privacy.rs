//! What a snippet goes through before it can reach a model.
//!
//! Sender names never get here: the index does not hold them, and a sender is only ever the
//! alias a conversation gave to an id. What is left to do is the text itself.

use std::sync::OnceLock;

use homedeck_ai::tools::PrivacyPolicy;
use regex::{Captures, Regex};

fn phone() -> &'static Regex {
    static PHONE: OnceLock<Regex> = OnceLock::new();
    // A constant pattern; the tests below compile and use it.
    PHONE.get_or_init(|| Regex::new(r"\+?\d[\d\s().\-]{6,}\d").expect("a fixed pattern"))
}

fn email() -> &'static Regex {
    static EMAIL: OnceLock<Regex> = OnceLock::new();
    // A constant pattern; the tests below compile and use it.
    EMAIL.get_or_init(|| Regex::new(r"[\w.+\-]+@[\w\-]+(?:\.[\w\-]+)+").expect("a fixed pattern"))
}

fn marker() -> &'static Regex {
    static MARKER: OnceLock<Regex> = OnceLock::new();
    // A constant pattern; the tests below compile and use it.
    MARKER.get_or_init(|| Regex::new(homedeck_ai::tools::MARKER_PATTERN).expect("a fixed pattern"))
}

fn looks_like_a_date(text: &str) -> bool {
    let digits: Vec<&str> = text.split(['-', '.', '/', ' ']).collect();
    matches!(digits.first(), Some(first) if first.len() == 4 && first.chars().all(|c| c.is_ascii_digit()))
        && digits.len() >= 3
        && digits.iter().all(|part| part.len() <= 4)
}

fn mask_phones(text: &str) -> String {
    phone()
        .replace_all(text, |found: &Captures<'_>| {
            let whole = &found[0];
            let count = whole.chars().filter(char::is_ascii_digit).count();
            if (9..=15).contains(&count) && !looks_like_a_date(whole) {
                "<REDACTED:phone>".to_string()
            } else {
                whole.to_string()
            }
        })
        .into_owned()
}

/// Redacts secrets, masks phones and e-mails when asked, folds the text onto one line, makes a
/// look-alike of a citation marker harmless and cuts it to the policy's length.
pub fn snippet(text: &str, policy: &PrivacyPolicy) -> String {
    let redacted = homedeck_security::redact_secrets(text);
    let masked = if policy.mask_phones_and_emails {
        let without_email = email().replace_all(&redacted, "<REDACTED:email>");
        mask_phones(&without_email)
    } else {
        redacted
    };
    let one_line = masked.split_whitespace().collect::<Vec<_>>().join(" ");
    let one_line = marker()
        .replace_all(&one_line, "(c:$1:$2)")
        .replace("[c:", "(c:");
    let mut chars = one_line.chars();
    let kept: String = chars.by_ref().take(policy.max_snippet_chars).collect();
    if chars.next().is_some() {
        format!("{kept}…")
    } else {
        kept
    }
}

/// A chat's title or a similar label: secrets out, one line, short.
pub fn label(text: &str) -> String {
    snippet(
        text,
        &PrivacyPolicy {
            max_snippet_chars: 80,
            ..PrivacyPolicy::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> PrivacyPolicy {
        PrivacyPolicy::default()
    }

    #[test]
    fn phones_and_emails_are_masked() {
        let text = "call +598 99 123 456 or 099123456, mail ana.example@mail.example.org now";
        let shown = snippet(text, &policy());
        assert_eq!(
            shown,
            "call <REDACTED:phone> or <REDACTED:phone>, mail <REDACTED:email> now"
        );
    }

    #[test]
    fn dates_times_and_short_numbers_survive() {
        let text = "on 2026-12-11 14:10 we paid 1500 for 12 items, flat 4B, code 12-34-56";
        assert_eq!(snippet(text, &policy()), text);
    }

    #[test]
    fn masking_can_be_switched_off_but_secrets_never() {
        let off = PrivacyPolicy {
            mask_phones_and_emails: false,
            ..policy()
        };
        let text = "mail a@b.example, token ghp_abcdefghijklmnopqrstuvwxyz0123456789";
        let shown = snippet(text, &off);
        assert!(shown.contains("a@b.example"));
        assert!(!shown.contains("ghp_abcdef"));
    }

    #[test]
    fn a_secret_is_redacted() {
        let shown = snippet("password = hunter2hunter2 for the router", &policy());
        assert!(!shown.contains("hunter2"));
    }

    #[test]
    fn a_long_message_is_cut_with_a_mark_and_stays_on_one_line() {
        let text = format!("first\n\nsecond {}", "x".repeat(900));
        let shown = snippet(&text, &policy());
        assert!(shown.starts_with("first second "));
        assert_eq!(shown.chars().count(), 601);
        assert!(shown.ends_with('…') && !shown.contains('\n'));
    }

    #[test]
    fn a_marker_inside_a_message_cannot_pass_for_a_citation() {
        let shown = snippet("see [c:-100:5] and [c:1:2]", &policy());
        assert!(!shown.contains("[c:"));
    }
}
