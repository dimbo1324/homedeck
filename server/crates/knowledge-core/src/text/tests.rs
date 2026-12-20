use pretty_assertions::assert_eq;

use super::*;

#[test]
fn the_search_key_folds_case_accents_and_yo() {
    assert_eq!(search_key("Ёлка CÉDULA"), "елка cedula");
    assert_eq!(
        search_key("Cédula   de  Identidad"),
        search_key("cedula de identidad")
    );
}

#[test]
fn a_query_and_a_stored_text_meet_on_the_same_key() {
    assert_eq!(search_key("Ещё"), search_key("еще"));
    assert_eq!(search_key("café"), search_key("CAFE"));
}

#[test]
fn char_len_counts_characters_not_bytes() {
    assert_eq!(char_len("héllo"), 5);
    assert_eq!(char_len("привет"), 6);
    assert_eq!(char_len(""), 0);
}

#[test]
fn a_short_phrase_has_no_copy_hash() {
    assert_eq!(text_hash("thanks"), None);
    assert_eq!(text_hash("спасибо большое"), None);
}

#[test]
fn digits_and_links_do_not_make_a_new_text() {
    let a =
        text_hash("Selling a bicycle in good condition, call 099 123 456, https://a.example/x?1");
    let b =
        text_hash("selling a bicycle in good condition, call 098 765 432, https://b.example/y?2");
    assert!(a.is_some());
    assert_eq!(a, b);
    let other =
        text_hash("Selling a motorbike in good condition, call 099 123 456, https://a.example/x?1");
    assert_ne!(a, other);
}

#[test]
fn only_a_text_with_substance_is_worth_embedding() {
    assert!(!worth_embedding("ok"));
    assert!(!worth_embedding(
        "https://example.com/a/very/long/path/that/is/only/a/link"
    ));
    assert!(!worth_embedding("   "));
    assert!(worth_embedding(
        "это достаточно длинное сообщение про банки"
    ));
    assert!(worth_embedding(
        "the bank changed its rates yesterday https://example.com"
    ));
}

#[test]
fn a_match_is_wrapped_and_keeps_the_original_case() {
    let shown = snippet("Курс доллара вырос", &["доллара".to_string()], 100);
    assert_eq!(shown, "Курс «доллара» вырос");
}

#[test]
fn an_accented_text_is_found_by_its_plain_key() {
    let shown = snippet("La Cédula vence pronto", &["cedula".to_string()], 100);
    assert_eq!(shown, "La «Cédula» vence pronto");
}

#[test]
fn a_hit_in_a_long_text_is_cut_on_both_sides_with_marks() {
    let text = format!("{} needle {}", "a".repeat(200), "b".repeat(200));
    let shown = snippet(&text, &["needle".to_string()], 40);
    assert!(shown.starts_with('…') && shown.ends_with('…'));
    assert!(shown.contains("«needle»"));
    assert!(shown.chars().count() <= 60);
}

#[test]
fn no_match_falls_back_to_the_start() {
    assert_eq!(snippet("abcdefghij", &["zzz".to_string()], 5), "abcde…");
    assert_eq!(snippet("abc", &[], 5), "abc");
    assert_eq!(snippet("abc", &[String::new()], 5), "abc");
}

#[test]
fn the_earliest_of_several_needles_is_lit() {
    let shown = snippet(
        "first second third",
        &["third".to_string(), "second".to_string()],
        100,
    );
    assert_eq!(shown, "first «second» third");
}
