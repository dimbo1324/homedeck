use super::*;

fn built(positive: &[&str]) -> Built {
    Built {
        strict: Fragment::truth(),
        relaxed: Fragment::truth(),
        has_text: !positive.is_empty(),
        positive: positive.iter().map(|text| (*text).to_string()).collect(),
        periods: vec![],
    }
}

#[test]
fn the_ranking_query_quotes_every_word_and_phrase() {
    assert_eq!(
        built(&["tasa", "credit card"]).rank_query(),
        "\"tasa\" \"credit card\""
    );
    assert_eq!(built(&["a\"b"]).rank_query(), "\"ab\"");
    assert_eq!(built(&[]).rank_query(), "");
}

#[test]
fn the_semantic_text_joins_the_words() {
    assert_eq!(built(&["tasa", "interes"]).semantic_text(), "tasa interes");
}

#[test]
fn the_needles_are_each_phrase_then_its_words() {
    assert_eq!(
        built(&["credit card", "bank"]).needles(),
        ["credit card", "credit", "card", "bank"]
    );
}
