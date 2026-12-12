//! Text keys against what ChatImport's own functions returned (`textnorm` and `layout`
//! golden sets). The Unicode tables are generated from the Python that ran ChatImport, so
//! every row is expected to agree; there is no allowlist of differences.

mod support;

use homedeck_chats::textnorm::{fold, search_key, slugify, transliterate};
use serde_json::Value;

fn text(value: &Value) -> &str {
    value.as_str().expect("a string")
}

#[test]
fn slugify_matches_chatimport_for_every_letter_of_the_table() {
    let index = support::index("layout");
    let rows = support::rows(&index, "slugify");
    assert!(rows.len() > 100);
    for row in rows {
        assert_eq!(
            slugify(text(&row["input"])),
            text(&row["expected"]),
            "{row}"
        );
    }
}

#[test]
fn a_name_of_only_symbols_becomes_chat() {
    for name in [
        "",
        " ",
        "!!!",
        "@#$%^&*()",
        "\u{1F600}",
        "-",
        "___",
        "\u{4E2D}\u{6587}",
    ] {
        assert_eq!(slugify(name), "chat", "{name:?}");
    }
}

#[test]
fn a_slug_is_cut_to_forty_characters_and_trimmed_at_both_ends() {
    let long = slugify(&format!("{}-{}", "a".repeat(39), "b".repeat(10)));
    assert_eq!(long, "a".repeat(39));
    assert_eq!(slugify("--Example Group--"), "example_group");
}

#[test]
fn fold_matches_chatimport() {
    let index = support::index("textnorm");
    for row in support::rows(&index, "fold") {
        assert_eq!(fold(text(&row["input"])), text(&row["expected"]), "{row}");
    }
}

#[test]
fn transliterate_matches_chatimport() {
    let index = support::index("textnorm");
    for row in support::rows(&index, "transliterate") {
        assert_eq!(
            transliterate(text(&row["input"])),
            text(&row["expected"]),
            "{row}"
        );
    }
}

#[test]
fn search_key_matches_chatimport_on_the_golden_strings() {
    let index = support::index("textnorm");
    for row in support::rows(&index, "search_key") {
        assert_eq!(
            search_key(text(&row["input"])),
            text(&row["expected"]),
            "{row}"
        );
    }
}

#[test]
fn every_character_of_the_sweep_gets_the_same_keys() {
    let index = support::index("textnorm");
    let rows = support::rows(&index, "sweep");
    assert!(rows.len() > 1500);
    for row in rows {
        let columns = row.as_array().expect("a row");
        let input = text(&columns[0]);
        assert_eq!(fold(input), text(&columns[1]), "fold {input:?}");
        assert_eq!(
            transliterate(input),
            text(&columns[2]),
            "transliterate {input:?}"
        );
        assert_eq!(search_key(input), text(&columns[3]), "search_key {input:?}");
        assert_eq!(slugify(input), text(&columns[4]), "slugify {input:?}");
    }
}

#[test]
fn the_tables_come_from_the_unicode_version_of_the_recording() {
    let index = support::index("textnorm");
    assert_eq!(
        index["unicode_version"],
        homedeck_chats::textnorm::UNICODE_VERSION
    );
}
