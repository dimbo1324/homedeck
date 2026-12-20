use sqlx::{Postgres, QueryBuilder};

use super::*;

fn render(fragment: &Fragment) -> String {
    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new("");
    fragment.push_into(&mut builder);
    builder.sql().as_str().to_string()
}

fn period() -> Period {
    Period {
        from: "2026-12-01T00:00:00Z".parse().unwrap(),
        to: "2026-12-08T00:00:00Z".parse().unwrap(),
        label: "a week".to_string(),
    }
}

#[test]
fn no_restriction_is_true() {
    let sql = render(
        &request_fragment(&RequestFilter {
            access: &Access::All,
            period: None,
            types: &[],
        })
        .unwrap(),
    );
    assert_eq!(sql, "TRUE");
}

#[test]
fn access_to_some_chats_is_a_bound_list_and_to_none_matches_nothing() {
    let only = Access::Only(vec![1, 2]);
    let sql = render(
        &request_fragment(&RequestFilter {
            access: &only,
            period: None,
            types: &[],
        })
        .unwrap(),
    );
    assert!(sql.contains("m.chat_id = ANY($1)"), "{sql}");
    let none = Access::Only(vec![]);
    let sql = render(
        &request_fragment(&RequestFilter {
            access: &none,
            period: None,
            types: &[],
        })
        .unwrap(),
    );
    assert!(sql.contains("ANY($1)"));
}

#[test]
fn a_period_is_a_half_open_range() {
    let period = period();
    let sql = render(
        &request_fragment(&RequestFilter {
            access: &Access::All,
            period: Some(&period),
            types: &[],
        })
        .unwrap(),
    );
    assert!(sql.contains("m.date >= $1 AND m.date < $2"), "{sql}");
}

#[test]
fn kinds_of_message_combine_with_or() {
    let types = vec![
        "voice".to_string(),
        "link".to_string(),
        "text".to_string(),
        "Photo".to_string(),
    ];
    let sql = render(
        &request_fragment(&RequestFilter {
            access: &Access::All,
            period: None,
            types: &types,
        })
        .unwrap(),
    );
    assert!(sql.contains(" OR "), "{sql}");
    assert!(sql.contains("cardinality(m.urls)"));
    assert!(sql.contains("NOT COALESCE("));
    assert!(sql.contains("message_media"));
}

#[test]
fn an_unknown_kind_lists_the_known_ones() {
    let types = vec!["hologram".to_string()];
    let error = request_fragment(&RequestFilter {
        access: &Access::All,
        period: None,
        types: &types,
    })
    .unwrap_err();
    let text = error.to_string();
    assert!(
        text.contains("hologram") && text.contains("voice, photo"),
        "{text}"
    );
}
