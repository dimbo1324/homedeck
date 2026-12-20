use std::collections::HashMap;

use jiff::tz::TimeZone;
use sqlx::{Postgres, QueryBuilder};

use super::*;

fn now() -> Timestamp {
    "2026-12-20T15:00:00Z".parse().unwrap()
}

fn render(fragment: &Fragment) -> String {
    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new("");
    fragment.push_into(&mut builder);
    builder.sql().as_str().to_string()
}

fn try_compile(text: &str) -> Result<Compiled, CompileError> {
    let query = Query::parse(text).expect("a valid query");
    let chats = HashMap::from([("@bancos".to_string(), vec![1, 2])]);
    let zone = TimeZone::get("America/Montevideo").unwrap();
    compile(
        &query,
        &CompileInput {
            now: now(),
            zone: &zone,
            chats: &chats,
        },
    )
}

fn strict(text: &str) -> String {
    render(&try_compile(text).unwrap().strict)
}

fn relaxed(text: &str) -> String {
    render(&try_compile(text).unwrap().relaxed)
}

#[test]
fn a_word_is_a_keyword_match_with_a_bound_value() {
    let sql = strict("inflation");
    assert!(sql.contains("m.tsv @@ hd_query($1)"), "{sql}");
    assert!(!sql.contains("ILIKE"), "{sql}");
    assert!(!sql.contains("inflation"));
}

#[test]
fn a_short_word_also_matches_as_a_substring() {
    let sql = strict("iva");
    assert!(sql.contains("m.tsv @@ hd_query($1)"));
    assert!(sql.contains("m.text ILIKE '%' || $2 || '%'"), "{sql}");
}

#[test]
fn text_made_of_symbols_is_found_as_a_substring() {
    assert!(strict("!!!").contains("ILIKE"));
}

#[test]
fn a_phrase_is_one_keyword_match_without_a_substring_fallback() {
    let sql = strict("\"credit card\"");
    assert_eq!(sql.matches("hd_query").count(), 1, "{sql}");
    assert!(!sql.contains("ILIKE"));
}

#[test]
fn every_query_hides_deleted_and_service_messages_by_default() {
    let sql = strict("inflation");
    assert!(sql.contains("m.deleted_at IS NULL"));
    assert!(sql.contains("m.service IS NULL"));
    assert!(strict("has:link").contains("m.deleted_at IS NULL"));
}

#[test]
fn asking_for_deleted_or_service_messages_lifts_that_default() {
    let deleted = strict("is:deleted");
    assert!(deleted.contains("m.deleted_at IS NOT NULL"));
    assert!(!deleted.contains("m.deleted_at IS NULL"));
    assert!(deleted.contains("m.service IS NULL"));
    let service = strict("is:service");
    assert!(service.contains("m.service IS NOT NULL"));
    assert!(!service.contains("m.service IS NULL"));
}

#[test]
fn an_exclusion_is_negated_and_missing_values_survive() {
    let sql = strict("inflation -fraud");
    assert!(sql.contains("NOT COALESCE("), "{sql}");
    assert!(!try_compile("-fraud").unwrap().has_text);
    assert!(try_compile("inflation -fraud").unwrap().has_text);
}

#[test]
fn or_and_brackets_group() {
    let sql = strict("(inflation OR deflation) rates");
    assert!(sql.contains(" OR "), "{sql}");
    assert_eq!(sql.matches("hd_query").count(), 3);
}

#[test]
fn the_relaxed_form_drops_the_words_but_keeps_filters_and_exclusions() {
    let sql = relaxed("inflation has:link -fraud");
    assert!(sql.contains("TRUE"), "{sql}");
    assert!(sql.contains("cardinality(m.urls)"));
    assert!(sql.contains("NOT COALESCE("));
    assert_eq!(
        sql.matches("hd_query").count(),
        1,
        "only the excluded word stays real: {sql}"
    );
}

#[test]
fn has_filters() {
    assert!(strict("has:link").contains("COALESCE(cardinality(m.urls), 0) > 0"));
    assert!(strict("has:media").contains("message_media"));
    for kind in [
        "photo",
        "video",
        "voice",
        "audio",
        "document",
        "sticker",
        "video-note",
    ] {
        let sql = strict(&format!("has:{kind}"));
        assert!(sql.contains("mm.type = ANY("), "{kind}: {sql}");
        assert!(sql.contains("m.media ->> 'type'"), "{kind}");
    }
    let error = try_compile("has:smell").unwrap_err();
    assert!(error.message.contains("has:"), "{error}");
}

#[test]
fn is_filters() {
    assert!(strict("is:reply").contains("m.reply_to IS NOT NULL"));
    assert!(strict("is:forward").contains("m.forwarded"));
    assert!(strict("is:forwarded").contains("m.forwarded"));
    assert!(strict("is:edited").contains("m.edit_date IS NOT NULL"));
    assert!(strict("is:thread-start").contains("FROM threads"));
    assert!(try_compile("is:happy").is_err());
}

#[test]
fn sender_filter_takes_a_number_only() {
    assert!(strict("from:123").contains("m.sender_id = $1"));
    assert!(try_compile("from:alice").is_err());
}

#[test]
fn length_filter_has_operators() {
    assert!(strict("len:>200").contains("char_length(m.text) > $1"));
    assert!(strict("len:<=5").contains("char_length(m.text) <= $1"));
    assert!(strict("len:7").contains("char_length(m.text) = $1"));
    assert!(strict("len:>=5").contains(">= $1"));
    assert!(try_compile("len:long").is_err());
    assert!(try_compile("len:>>5").is_err());
}

#[test]
fn date_filters_bound_the_message_date() {
    assert!(strict("since:2026-11-01").contains("m.date >= $1"));
    assert!(strict("until:2026-11-01").contains("m.date < $1"));
    for filter in ["on:2026-11-01", "period:2026-11-01..2026-11-10"] {
        let sql = strict(filter);
        assert!(
            sql.contains("m.date >= $1") && sql.contains("m.date < $2"),
            "{filter}: {sql}"
        );
    }
    assert!(
        !try_compile("period:2026-11-01..2026-11-10")
            .unwrap()
            .periods
            .is_empty()
    );
    assert!(
        try_compile("since:banana")
            .unwrap_err()
            .message
            .contains("period")
    );
}

#[test]
fn chat_filter_uses_the_resolved_ids_and_refuses_an_unknown_name() {
    assert!(strict("chat:@bancos").contains("m.chat_id = ANY($1)"));
    assert!(
        try_compile("chat:@nowhere")
            .unwrap_err()
            .message
            .contains("not known")
    );
}

#[test]
fn language_and_topic_filters() {
    assert!(strict("lang:RU").contains("m.lang = $1"));
    assert!(strict("topic:7").contains("t.topic_id = $1"));
    assert!(strict("topic:bancos").contains("t.label ILIKE '%' || $1 || '%'"));
}

#[test]
fn an_error_carries_the_position_of_the_filter() {
    let error = try_compile("inflation has:smell").unwrap_err();
    assert_eq!(error.position, Some(11));
    assert!(error.to_string().contains("(character 11)"));
}

#[test]
fn what_a_person_types_never_becomes_sql_text() {
    let hostile = "\"'; DROP TABLE messages; --\" lang:ru'--";
    let sql = strict(hostile);
    for forbidden in ["DROP", "--", "messages;", "';"] {
        assert!(!sql.contains(forbidden), "{forbidden} in {sql}");
    }
    let sql = strict("topic:x%_'y from:1 chat:@bancos");
    assert!(!sql.contains("x%_"));
}

#[test]
fn bind_numbers_are_dense() {
    let sql = strict("bank has:voice len:>3 since:2026-11-01 chat:@bancos");
    let highest = (1..40)
        .filter(|n| sql.contains(&format!("${n}")))
        .max()
        .unwrap();
    for number in 1..=highest {
        assert!(
            sql.contains(&format!("${number}")),
            "${number} missing in {sql}"
        );
    }
}

#[test]
fn a_stop_word_beside_real_words_restricts_nothing() {
    let sql = strict("tasa de interés");
    assert_eq!(
        sql.matches("hd_query").count(),
        2,
        "only tasa and interés are required: {sql}"
    );
    let russian = strict("счёт в банке");
    assert_eq!(russian.matches("hd_query").count(), 2, "{russian}");
}

#[test]
fn an_excluded_stop_word_excludes_nothing() {
    let sql = strict("banco -de");
    assert_eq!(sql.matches("hd_query").count(), 1, "{sql}");
    assert!(sql.contains("NOT"), "the negation stays, over FALSE: {sql}");
}

#[test]
fn a_query_of_stop_words_only_still_searches_for_them() {
    assert_eq!(strict("de").matches("hd_query").count(), 1);
    assert_eq!(strict("the and").matches("hd_query").count(), 2);
}

#[test]
fn a_quoted_phrase_keeps_its_stop_words() {
    let sql = strict("\"tasa de interés\"");
    assert_eq!(sql.matches("hd_query").count(), 1, "{sql}");
}
