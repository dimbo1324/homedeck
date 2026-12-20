use std::collections::HashSet;

use super::*;

fn member(msg: i64, text: &str, link: Option<&str>) -> Member {
    Member {
        id: (1, msg),
        text: text.to_string(),
        extras: vec!["media text: расшифровка".to_string()],
        public_link: link.map(str::to_string),
    }
}

#[test]
fn members_are_numbered_with_their_extras_and_public_link() {
    let context = ItemContext {
        members: vec![
            member(1, "первое\nсообщение", Some("https://t.me/pub/1")),
            member(2, "второе", None),
        ],
        allowed_links: HashSet::new(),
        private_grams: HashSet::new(),
    };
    let rendered = render(&context);
    assert!(
        rendered.starts_with(
            "[1] первое сообщение (media text: расшифровка) (url: https://t.me/pub/1)\n"
        )
    );
    assert!(rendered.contains("[2] второе (media text: расшифровка)\n"));
    assert!(!rendered.contains("[2] второе (media text: расшифровка) (url"));
}

#[test]
fn the_prompt_stops_at_its_size_budget() {
    let long = "я".repeat(600);
    let context = ItemContext {
        members: (0..100).map(|n| member(n, &long, None)).collect(),
        allowed_links: HashSet::new(),
        private_grams: HashSet::new(),
    };
    let rendered = render(&context);
    assert!(rendered.chars().count() <= 14_000);
    assert!(rendered.lines().count() < 100);
}

#[test]
fn an_empty_context_renders_nothing() {
    assert_eq!(render(&ItemContext::default()), "");
}
