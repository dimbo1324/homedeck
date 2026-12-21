use jiff::tz::TimeZone;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use server_common::api::DigestItemView;
use server_common::digest_render;

use super::{Header, apply_edit, edited_header, header_of, mark_removed, render, title_of};

fn view(
    no: u32,
    rubric: &str,
    title: &str,
    body: &str,
    links: &[&str],
    removed: bool,
) -> DigestItemView {
    DigestItemView {
        no,
        rubric: rubric.into(),
        title: title.into(),
        body: body.into(),
        links: links.iter().map(|link| (*link).to_string()).collect(),
        score: 1.5,
        removed,
    }
}

fn stored(items: &[DigestItemView]) -> Value {
    serde_json::to_value(items).expect("items serialise")
}

fn sample() -> Vec<DigestItemView> {
    vec![
        view(
            1,
            "Главное",
            "Новые правила для ВНЖ",
            "Срок ожидания вырос.\n\nДетали ниже.",
            &["https://t.me/uy_docs/10"],
            false,
        ),
        view(
            2,
            "Банки и деньги",
            "Комиссии за перевод",
            "Wise снизил комиссию.",
            &[],
            false,
        ),
        view(
            3,
            "Ваши чаты",
            "Спор про апостиль",
            "Обсуждают срок.",
            &["https://t.me/uy_docs/11", "https://t.me/uy_docs/12"],
            false,
        ),
    ]
}

fn zone() -> TimeZone {
    TimeZone::get("America/Montevideo").expect("a zone")
}

fn at(text: &str) -> jiff::Timestamp {
    text.parse().expect("an instant")
}

#[test]
fn the_header_is_read_back_from_the_rendered_text() {
    let items = sample();
    let text = digest_render::markdown("Дайджест недели", "8–14 декабря", &items);
    let header = header_of(
        Some(&text),
        at("2026-12-08T00:00:00Z"),
        at("2026-12-14T00:00:00Z"),
        &zone(),
    );
    assert_eq!(header.title, "Дайджест недели");
    assert_eq!(header.period_label, "8–14 декабря");
}

#[test]
fn a_digest_without_a_readable_header_gets_defaults_with_dates_in_the_owners_zone() {
    let header = header_of(
        None,
        at("2026-12-08T02:00:00Z"),
        at("2026-12-15T02:00:00Z"),
        &zone(),
    );
    assert_eq!(header.title, "Дайджест");
    assert_eq!(header.period_label, "2026-12-07 – 2026-12-14");
}

#[test]
fn an_edit_without_the_heading_or_the_period_keeps_the_stored_ones() {
    let stored = || Header {
        title: "Дайджест недели".into(),
        period_label: "8–14 декабря".into(),
    };
    let bare = edited_header("## Главное\n\n**1. Срок**\n\nВырос.\n", stored());
    assert_eq!(bare.title, "Дайджест недели");
    assert_eq!(bare.period_label, "8–14 декабря");
    let renamed = edited_header("# Новое имя\n\n**1. Срок**\n\nВырос.\n", stored());
    assert_eq!(renamed.title, "Новое имя");
    assert_eq!(renamed.period_label, "8–14 декабря");
}

#[test]
fn a_line_inside_an_item_is_never_the_heading() {
    let text = "**1. Срок**\n\n# не заголовок\n_не период_\n";
    assert_eq!(title_of(text), None);
    let kept = edited_header(
        text,
        Header {
            title: "T".into(),
            period_label: "P".into(),
        },
    );
    assert_eq!(
        (kept.title.as_str(), kept.period_label.as_str()),
        ("T", "P")
    );
}

#[test]
fn rendering_matches_the_shared_renderer() {
    let header = Header {
        title: "T".into(),
        period_label: "P".into(),
    };
    let items = sample();
    assert_eq!(
        render(&header, &items),
        digest_render::markdown("T", "P", &items)
    );
}

#[test]
fn rendered_text_read_back_changes_nothing() {
    let items = sample();
    let existing = stored(&items);
    let text = digest_render::markdown("Дайджест", "период", &items);
    let merged = apply_edit(&existing, &text).expect("parses");
    assert_eq!(merged, existing);
}

#[test]
fn an_item_missing_from_the_text_is_marked_removed_and_keeps_its_other_fields() {
    let items = sample();
    let existing = stored(&items);
    let text = digest_render::markdown("Д", "п", &[items[0].clone(), items[2].clone()]);
    let merged = apply_edit(&existing, &text).expect("parses");
    assert_eq!(merged[1]["removed"], true);
    assert_eq!(merged[1]["score"], 1.5);
    assert_eq!(merged[0]["removed"], false);
}

#[test]
fn an_already_removed_item_stays_removed_through_a_round_trip() {
    let mut items = sample();
    items[1].removed = true;
    let existing = stored(&items);
    let text = digest_render::markdown("Д", "п", &items);
    assert!(!text.contains("Комиссии"));
    let merged = apply_edit(&existing, &text).expect("parses");
    assert_eq!(merged, existing);
}

#[test]
fn an_edited_title_body_and_links_replace_the_stored_ones() {
    let existing = stored(&sample());
    let text = "# Д\n\n_п_\n\n## Главное\n\n**1. Другой заголовок**\n\nНовый текст.\n- https://example.org/a\n\n## Банки и деньги\n\n**2. Комиссии за перевод**\n\nWise снизил комиссию.\n\n## Ваши чаты\n\n**3. Спор про апостиль**\n\nОбсуждают срок.\n- https://t.me/uy_docs/11\n";
    let merged = apply_edit(&existing, text).expect("parses");
    assert_eq!(merged[0]["title"], "Другой заголовок");
    assert_eq!(merged[0]["body"], "Новый текст.");
    assert_eq!(merged[0]["links"], json!(["https://example.org/a"]));
    assert_eq!(merged[2]["links"], json!(["https://t.me/uy_docs/11"]));
    assert_eq!(merged[1]["links"], json!([]));
}

#[test]
fn an_item_the_store_does_not_know_is_added_with_a_zero_score() {
    let existing = stored(&sample());
    let mut text = digest_render::markdown("Д", "п", &sample());
    text.push_str("\n**9. Добавлено вручную**\n\nТекст.\n");
    let merged = apply_edit(&existing, &text).expect("parses");
    let added = merged
        .as_array()
        .expect("an array")
        .last()
        .expect("an item");
    assert_eq!(added["no"], 9);
    assert_eq!(added["score"], 0.0);
    assert_eq!(added["removed"], false);
    assert_eq!(added["rubric"], "Ваши чаты");
}

#[test]
fn items_before_any_rubric_go_to_the_first_rubric() {
    let merged = apply_edit(&json!([]), "**1. Заголовок**\n\nТекст.\n").expect("parses");
    assert_eq!(merged[0]["rubric"], digest_render::RUBRICS[0]);
}

#[test]
fn the_same_number_twice_is_refused() {
    let text = "**1. A**\n\nx\n\n**1. B**\n\ny\n";
    assert!(
        apply_edit(&json!([]), text)
            .expect_err("an error")
            .contains("twice")
    );
}

#[test]
fn a_text_without_items_is_refused() {
    let error = apply_edit(&json!([]), "# Только заголовок\n\n_период_\n").expect_err("an error");
    assert!(error.contains("no items"));
}

#[test]
fn an_item_without_text_is_refused() {
    let error =
        apply_edit(&json!([]), "**1. Пусто**\n\n**2. Есть**\n\nтекст\n").expect_err("an error");
    assert!(error.contains("item 1"));
}

#[test]
fn a_text_over_the_limit_is_refused() {
    let text = format!("**1. A**\n\n{}", "x".repeat(64 * 1024 + 1));
    assert!(
        apply_edit(&json!([]), &text)
            .expect_err("an error")
            .contains("too long")
    );
}

#[test]
fn bold_lines_that_are_not_numbered_headers_stay_in_the_body() {
    let merged = apply_edit(&json!([]), "**1. A**\n\n**Важно** не заголовок\n").expect("parses");
    assert_eq!(merged[0]["body"], "**Важно** не заголовок");
}

#[test]
fn a_dash_line_that_is_not_a_link_stays_in_the_body() {
    let merged = apply_edit(
        &json!([]),
        "**1. A**\n\n- первый пункт\n- https://x.org/a\n",
    )
    .expect("parses");
    assert_eq!(merged[0]["body"], "- первый пункт");
    assert_eq!(merged[0]["links"], json!(["https://x.org/a"]));
}

#[test]
fn removing_an_item_marks_it_and_reports_whether_it_existed() {
    let mut items = stored(&sample());
    assert!(mark_removed(&mut items, 2));
    assert_eq!(items[1]["removed"], true);
    assert_eq!(items[0]["removed"], false);
    assert!(!mark_removed(&mut items, 99));
    assert!(!mark_removed(&mut json!({"not": "an array"}), 1));
}

#[test]
fn removing_an_item_twice_is_harmless() {
    let mut items = stored(&sample());
    assert!(mark_removed(&mut items, 1));
    assert!(mark_removed(&mut items, 1));
    assert_eq!(items[0]["removed"], true);
}
