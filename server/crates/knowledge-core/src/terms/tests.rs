use pretty_assertions::assert_eq;

use super::*;

#[test]
fn stop_words_of_the_three_languages_are_known() {
    assert!(is_stop_word("и"));
    assert!(is_stop_word("the"));
    assert!(is_stop_word("de"));
    assert!(!is_stop_word("bank"));
    assert!(!is_stop_word("банк"));
}

#[test]
fn words_are_folded_trimmed_and_without_numbers_links_and_single_letters() {
    assert_eq!(
        words("Hello, THE bank 2026! a https://example.com/x"),
        ["hello", "the", "bank"]
    );
    assert_eq!(words("Счёт, ёлка"), ["счет", "елка"]);
}

#[test]
fn single_letter_words_are_dropped_before_the_n_grams_are_made() {
    assert_eq!(terms("счёт в банке"), ["счет", "банке", "счет банке"]);
}

#[test]
fn a_term_never_starts_or_ends_with_a_stop_word() {
    assert_eq!(
        terms("the bank of america"),
        ["bank", "america", "bank of america"]
    );
}

#[test]
fn a_repeated_term_is_counted_once_per_text() {
    assert_eq!(
        terms("bank bank bank"),
        ["bank", "bank bank", "bank bank bank"]
    );
}

#[test]
fn a_link_contributes_nothing() {
    let found = terms("check https://example.com/page now");
    assert!(found.iter().all(|term| !term.contains("example")));
}

#[test]
fn an_empty_or_stop_only_text_has_no_terms() {
    assert!(terms("").is_empty());
    assert!(terms("и в на the of").is_empty());
}
