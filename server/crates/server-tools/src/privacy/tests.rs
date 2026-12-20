use pretty_assertions::assert_eq;

use super::*;

#[test]
fn a_secret_is_redacted() {
    let shown = sanitize("password = hunter2hunter2 for the router");
    assert!(!shown.contains("hunter2hunter2"), "{shown}");
    assert!(shown.contains("router"));
}

#[test]
fn phones_and_emails_are_masked_but_dates_and_small_numbers_survive() {
    assert_eq!(
        sanitize("call +598 99 123 456 or 099123456, mail ana.example@mail.example.org now"),
        "call <REDACTED:phone> or <REDACTED:phone>, mail <REDACTED:email> now"
    );
    let plain = "on 2026-12-11 14:10 we paid 1500 for 12 items, flat 4B, code 12-34-56";
    assert_eq!(sanitize(plain), plain);
}

#[test]
fn a_look_alike_of_a_citation_marker_is_made_harmless() {
    let shown = sanitize("see [c:-100:5] and [c:1:2] and [c:broken");
    assert!(!shown.contains("[c:"), "{shown}");
    assert!(shown.contains("(c:-100:5)"));
}

#[test]
fn text_is_folded_to_one_line_and_clipped_with_a_mark() {
    assert_eq!(one_line("a\n\n b\t c"), "a b c");
    assert_eq!(clip("abcdef", 3), ("abc…".to_string(), true));
    assert_eq!(clip("abc", 3), ("abc".to_string(), false));
    assert_eq!(clip("ёёё", 2).0, "ёё…");
}

#[test]
fn a_label_is_one_short_clean_line() {
    let shown = label(&format!(
        "Chat\nwith token = abcdef123456 {}",
        "x".repeat(200)
    ));
    assert!(!shown.contains('\n'));
    assert!(shown.chars().count() <= LABEL_CHARS + 1);
    assert!(!shown.contains("abcdef123456"));
}

#[test]
fn a_line_is_sanitised_folded_and_cut_to_size() {
    let shown = line("first\nsecond +598 99 123 456", 100);
    assert_eq!(shown, "first second <REDACTED:phone>");
    assert_eq!(line("x".repeat(50).as_str(), 10).chars().count(), 11);
}

#[test]
fn senders_are_numbered_in_order_of_appearance_and_stay_so() {
    let mut aliases = Aliases::default();
    assert_eq!(aliases.alias(900), "u1");
    assert_eq!(aliases.alias(42), "u2");
    assert_eq!(aliases.alias(900), "u1");
    assert_eq!(aliases.alias_of(None), "unknown");
    assert_eq!(aliases.alias_of(Some(42)), "u2");
    assert_eq!(aliases.pairs(), [(900, 1), (42, 2)]);
}

#[test]
fn a_restored_table_continues_the_numbering() {
    let mut aliases = Aliases::from_pairs([(900, 1), (42, 2)]);
    assert_eq!(aliases.alias(7), "u3");
    assert_eq!(aliases.alias(900), "u1");
}

#[test]
fn an_alias_says_nothing_about_the_id() {
    let mut aliases = Aliases::default();
    assert!(!aliases.alias(123456789).contains("123456789"));
}
