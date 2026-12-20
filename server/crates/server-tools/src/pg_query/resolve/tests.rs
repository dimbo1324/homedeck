use super::*;

fn values(text: &str) -> Vec<String> {
    let query = Query::parse(text).unwrap();
    let mut out = Vec::new();
    query.terms.iter().for_each(|term| collect(term, &mut out));
    out
}

#[test]
fn every_chat_filter_is_found_even_inside_brackets_and_exclusions() {
    assert_eq!(
        values("chat:@a bank (chat:@b OR chat:@c) -chat:@d"),
        ["@a", "@b", "@c", "@d"]
    );
}

#[test]
fn other_filters_and_words_are_not_chat_filters() {
    assert!(values("bank has:link from:1").is_empty());
}
