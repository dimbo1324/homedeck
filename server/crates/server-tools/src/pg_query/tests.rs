use jiff::Timestamp;
use sqlx::{Postgres, QueryBuilder};

use super::*;

fn render(fragment: &Fragment) -> String {
    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new("");
    fragment.push_into(&mut builder);
    builder.sql().as_str().to_string()
}

#[test]
fn an_empty_all_is_true_and_an_empty_any_is_false() {
    assert_eq!(render(&Fragment::all(vec![])), "TRUE");
    assert_eq!(render(&Fragment::any(vec![])), "FALSE");
}

#[test]
fn all_and_any_join_in_brackets() {
    let parts = vec![Fragment::sql("a"), Fragment::sql("b"), Fragment::sql("c")];
    assert_eq!(render(&Fragment::all(parts.clone())), "(a AND b AND c)");
    assert_eq!(render(&Fragment::any(parts)), "(a OR b OR c)");
    assert_eq!(render(&Fragment::all(vec![Fragment::sql("a")])), "(a)");
}

#[test]
fn not_keeps_a_missing_value_in_the_result() {
    assert_eq!(
        render(&Fragment::sql("x = 1").not()),
        "NOT COALESCE(x = 1, FALSE)"
    );
}

#[test]
fn binds_are_numbered_in_order_across_fragments_and_never_inlined() {
    let fragment = Fragment::all(vec![
        Fragment::sql("m.chat_id = ANY(")
            .bind(Bind::Ints(vec![1, 2]))
            .text(")"),
        Fragment::sql("m.text ILIKE ").bind(Bind::Text("'; DROP TABLE messages; --".to_string())),
        Fragment::sql("m.date >= ").bind(Bind::Time(Timestamp::UNIX_EPOCH)),
        Fragment::sql("m.lang = ANY(")
            .bind(Bind::Texts(vec!["ru".to_string()]))
            .text(")"),
        Fragment::sql("m.sender_id = ").bind(Bind::Int(7)),
    ]);
    let sql = render(&fragment);
    for number in 1..=5 {
        assert!(sql.contains(&format!("${number}")), "{sql}");
    }
    assert!(!sql.contains("$6"));
    assert!(!sql.contains("DROP"));
    assert!(!sql.contains("1970"));
}

#[test]
fn a_prefix_in_the_builder_shifts_nothing_but_the_text() {
    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new("SELECT 1 WHERE ");
    Fragment::sql("a = ")
        .bind(Bind::Int(1))
        .push_into(&mut builder);
    builder.push(" AND ");
    Fragment::sql("b = ")
        .bind(Bind::Int(2))
        .push_into(&mut builder);
    assert_eq!(builder.sql(), "SELECT 1 WHERE a = $1 AND b = $2");
}
