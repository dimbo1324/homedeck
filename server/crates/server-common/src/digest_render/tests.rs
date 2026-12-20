use pretty_assertions::assert_eq;
use serde_json::json;

use super::*;

fn item(
    no: u32,
    rubric: &str,
    title: &str,
    body: &str,
    links: &[&str],
    removed: bool,
) -> DigestItemView {
    DigestItemView {
        no,
        rubric: rubric.to_string(),
        title: title.to_string(),
        body: body.to_string(),
        links: links.iter().map(|link| (*link).to_string()).collect(),
        score: 1.0,
        removed,
    }
}

#[test]
fn items_follow_the_rubric_order_then_their_number() {
    let items = [
        item(1, "Документы", "d1", "b", &[], false),
        item(2, "Главное", "m2", "b", &[], false),
        item(3, "Банки и деньги", "k3", "b", &[], false),
        item(4, "Главное", "m4", "b", &[], false),
        item(5, "Другое", "o5", "b", &[], false),
    ];
    let order: Vec<u32> = visible_items(&items).iter().map(|item| item.no).collect();
    assert_eq!(order, [2, 4, 3, 1, 5]);
}

#[test]
fn a_removed_item_is_hidden_everywhere() {
    let items = [
        item(1, "Главное", "keep", "b", &[], false),
        item(2, "Главное", "gone", "b", &[], true),
    ];
    assert!(!markdown("T", "L", &items).contains("gone"));
    assert!(
        telegram_html_parts("T", "L", &items)
            .iter()
            .all(|part| !part.contains("gone"))
    );
    assert!(!telegraph_nodes("L", &items).to_string().contains("gone"));
}

#[test]
fn markdown_has_a_title_a_period_rubrics_items_and_links() {
    let items = [item(
        1,
        "Главное",
        "Title",
        "Body",
        &["https://t.me/x/1"],
        false,
    )];
    assert_eq!(
        markdown("T", "L", &items),
        "# T\n\n_L_\n\n## Главное\n\n**1. Title**\n\nBody\n- https://t.me/x/1\n"
    );
}

#[test]
fn a_rubric_heading_appears_once_for_its_items() {
    let items = [
        item(1, "Главное", "a", "b", &[], false),
        item(2, "Главное", "c", "d", &[], false),
    ];
    assert_eq!(markdown("T", "L", &items).matches("## Главное").count(), 1);
}

#[test]
fn html_text_and_attributes_are_escaped() {
    let items = [item(
        1,
        "Главное",
        "A & <b>",
        "x < y > z",
        &["https://a.example/?q=\"1\"&r=2"],
        false,
    )];
    let html = telegram_html_parts("T & Co", "L", &items).join("\n");
    assert!(html.contains("<b>T &amp; Co</b>"));
    assert!(html.contains("A &amp; &lt;b&gt;"));
    assert!(html.contains("x &lt; y &gt; z"));
    assert!(html.contains("href=\"https://a.example/?q=&quot;1&quot;&amp;r=2\""));
    assert!(html.contains("[1]</a>"));
}

#[test]
fn a_short_digest_is_one_part() {
    let items = [item(1, "Главное", "a", "b", &[], false)];
    let parts = telegram_html_parts("T", "L", &items);
    assert_eq!(parts.len(), 1);
    assert!(!needs_telegraph(&parts));
}

#[test]
fn a_long_digest_splits_between_items_never_inside_one() {
    let items: Vec<DigestItemView> = (1..=10)
        .map(|no| {
            item(
                no,
                "Главное",
                &format!("TITLE{no}END"),
                &format!("BODY{no}:{}:END{no}", "ж".repeat(900)),
                &[],
                false,
            )
        })
        .collect();
    let parts = telegram_html_parts("T", "L", &items);
    assert!(parts.len() > 1);
    assert!(needs_telegraph(&parts));
    for part in &parts {
        assert!(part.chars().count() <= TELEGRAM_LIMIT);
    }
    for no in 1..=10 {
        let holders: Vec<&String> = parts
            .iter()
            .filter(|part| part.contains(&format!("TITLE{no}END")))
            .collect();
        assert_eq!(holders.len(), 1, "item {no}");
        assert!(
            holders[0].contains(&format!("BODY{no}:")) && holders[0].contains(&format!("END{no}"))
        );
    }
}

#[test]
fn an_oversized_item_is_cut_and_loses_nothing() {
    let items = [item(1, "Главное", "T", &"x".repeat(5000), &[], false)];
    let parts = telegram_html_parts("T", "L", &items);
    assert!(parts.len() >= 2);
    assert!(
        parts
            .iter()
            .all(|part| part.chars().count() <= TELEGRAM_LIMIT)
    );
    let total: usize = parts.iter().map(|part| part.matches('x').count()).sum();
    assert_eq!(total, 5000);
}

#[test]
fn an_empty_digest_is_just_the_header() {
    let parts = telegram_html_parts("T", "L", &[]);
    assert_eq!(parts, ["<b>T</b>\n<i>L</i>"]);
}

#[test]
fn telegraph_nodes_follow_its_format() {
    let items = [
        item(
            1,
            "Главное",
            "Title",
            "Body",
            &["https://t.me/x/1", "https://t.me/x/2"],
            false,
        ),
        item(2, "Документы", "Second", "More", &[], false),
    ];
    let nodes = telegraph_nodes("Period", &items);
    let nodes = nodes.as_array().unwrap();
    assert_eq!(
        nodes[0],
        json!({ "tag": "p", "children": [{ "tag": "em", "children": ["Period"] }] })
    );
    assert_eq!(nodes[1], json!({ "tag": "h3", "children": ["Главное"] }));
    assert_eq!(nodes[2], json!({ "tag": "h4", "children": ["1. Title"] }));
    assert_eq!(nodes[3], json!({ "tag": "p", "children": ["Body"] }));
    assert_eq!(nodes[4]["children"][1]["attrs"]["href"], "https://t.me/x/2");
    assert_eq!(nodes[5], json!({ "tag": "h3", "children": ["Документы"] }));
    assert_eq!(nodes.len(), 8);
}
