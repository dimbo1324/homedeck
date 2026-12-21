use super::{TableInfo, quote};

fn table(schema: &str, name: &str) -> TableInfo {
    TableInfo {
        schema: schema.into(),
        name: name.into(),
        bytes: 0,
    }
}

#[test]
fn identifiers_are_quoted_and_a_quote_inside_one_is_doubled() {
    assert_eq!(quote("messages_2026_12"), "\"messages_2026_12\"");
    assert_eq!(quote("we\"ird"), "\"we\"\"ird\"");
    assert_eq!(quote("semi;colon --"), "\"semi;colon --\"");
}

#[test]
fn a_table_is_named_plainly_for_the_manifest_and_quoted_for_sql() {
    let info = table("public", "messages_2026_12");
    assert_eq!(info.qualified(), "public.messages_2026_12");
    assert_eq!(info.quoted(), "\"public\".\"messages_2026_12\"");
}
