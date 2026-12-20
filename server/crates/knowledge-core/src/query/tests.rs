use pretty_assertions::assert_eq;

use super::*;

fn parse(text: &str) -> Query {
    Query::parse(text).expect("a valid query")
}

#[test]
fn positive_text_has_words_and_phrases_but_not_exclusions_or_filters() {
    let query = parse("Bank \"credit card\" -fraud has:link");
    assert_eq!(positive_text(&query), ["bank", "credit card"]);
}

#[test]
fn positive_text_looks_inside_or_and_brackets() {
    assert_eq!(positive_text(&parse("(a1 OR b2) c3")), ["a1", "b2", "c3"]);
}

#[test]
fn an_empty_query_has_nothing() {
    let query = parse("");
    assert!(query.is_empty());
    assert!(positive_text(&query).is_empty());
    assert!(filters(&query).is_empty());
}

#[test]
fn filters_come_in_order_with_their_raw_values() {
    let query = parse("since:2026-11-01 bank chat:@uy_bancos is:reply");
    assert_eq!(
        filters(&query),
        [
            (FilterName::Since, "2026-11-01".to_string()),
            (FilterName::Chat, "@uy_bancos".to_string()),
            (FilterName::Is, "reply".to_string()),
        ]
    );
}

#[test]
fn a_negated_filter_is_still_reported() {
    let query = parse("-is:forwarded");
    assert_eq!(filters(&query), [(FilterName::Is, "forwarded".to_string())]);
}

#[test]
fn a_filter_without_a_value_is_an_error() {
    assert!(Query::parse("has:").is_err());
}

#[test]
fn a_word_that_only_looks_like_a_filter_is_text() {
    assert_eq!(positive_text(&parse("10:30")), ["10:30"]);
}
