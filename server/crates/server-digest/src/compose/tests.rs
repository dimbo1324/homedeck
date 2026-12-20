use std::collections::HashSet;

use super::*;
use crate::context::{ItemContext, Member};
use crate::guard;

fn member(msg: i64, text: &str, link: Option<&str>) -> Member {
    Member {
        id: (1, msg),
        text: text.to_string(),
        extras: Vec::new(),
        public_link: link.map(str::to_string),
    }
}

fn context() -> ItemContext {
    let public = "https://t.me/pub/1";
    let private_text = "Нужно срочно сдать документы на вид на жительство до конца месяца";
    ItemContext {
        members: vec![
            member(1, "публичное сообщение", Some(public)),
            member(2, private_text, None),
        ],
        allowed_links: HashSet::from([public.to_string(), "https://t.me/pub/2".to_string()]),
        private_grams: guard::grams(private_text),
    }
}

fn reply(title: &str, body: &str, links: &[&str], rubric: Option<&str>) -> Reply {
    Reply {
        title: title.to_string(),
        body: body.to_string(),
        links: links.iter().map(|l| (*l).to_string()).collect(),
        rubric: rubric.map(str::to_string),
    }
}

#[test]
fn only_public_links_of_the_items_members_survive() {
    let composed = validate(
        reply(
            "Заголовок",
            "Тело",
            &[
                "https://t.me/pub/2",
                "https://t.me/pub/2",
                "https://t.me/pub/999",
                "https://evil.example/",
            ],
            None,
        ),
        &context(),
    )
    .unwrap();
    assert_eq!(composed.links, vec!["https://t.me/pub/2".to_string()]);
}

#[test]
fn without_valid_links_the_first_public_member_link_is_used() {
    let composed = validate(
        reply("Заголовок", "Тело", &["https://evil.example/"], None),
        &context(),
    )
    .unwrap();
    assert_eq!(composed.links, vec!["https://t.me/pub/1".to_string()]);
}

#[test]
fn at_most_three_links_are_kept() {
    let mut context = context();
    for n in 3..8 {
        context
            .allowed_links
            .insert(format!("https://t.me/pub/{n}"));
    }
    let links = [
        "https://t.me/pub/1",
        "https://t.me/pub/2",
        "https://t.me/pub/3",
        "https://t.me/pub/4",
    ];
    assert_eq!(
        validate(reply("З", "Т", &links, None), &context)
            .unwrap()
            .links
            .len(),
        3
    );
}

#[test]
fn an_unknown_rubric_falls_back_and_a_known_one_stays() {
    assert_eq!(
        validate(reply("З", "Т", &[], Some("Спорт")), &context())
            .unwrap()
            .rubric,
        "Главное"
    );
    assert_eq!(
        validate(reply("З", "Т", &[], Some("Документы")), &context())
            .unwrap()
            .rubric,
        "Документы"
    );
    assert_eq!(
        validate(reply("З", "Т", &[], None), &context())
            .unwrap()
            .rubric,
        "Главное"
    );
}

#[test]
fn mentions_and_phone_numbers_are_scrubbed_from_title_and_body() {
    let composed = validate(
        reply(
            "Звоните @boss",
            "Пишите @someone или +598 99 123 456",
            &[],
            None,
        ),
        &context(),
    )
    .unwrap();
    assert_eq!(composed.title, "Звоните");
    assert_eq!(composed.body, "Пишите или");
}

#[test]
fn an_empty_title_or_body_is_unusable() {
    assert!(validate(reply("", "Тело", &[], None), &context()).is_none());
    assert!(
        validate(
            reply("Заголовок", "  @only_mention ", &[], None),
            &context()
        )
        .is_none()
    );
}

#[test]
fn a_body_sharing_an_eight_word_run_with_a_private_chat_is_rejected() {
    let copied = "Сказали что нужно срочно сдать документы на вид на жительство до конца месяца";
    assert!(validate(reply("Заголовок", copied, &[], None), &context()).is_none());
    assert!(validate(reply(copied, "Тело", &[], None), &context()).is_none());
}

#[test]
fn a_run_shared_with_a_public_chat_is_allowed() {
    let mut context = context();
    context.private_grams.clear();
    let copied = "Сказали что нужно срочно сдать документы на вид на жительство до конца месяца";
    assert!(validate(reply("Заголовок", copied, &[], None), &context).is_some());
}

#[test]
fn the_extractive_item_says_only_what_the_numbers_say() {
    let terms = vec!["банк".to_string()];
    let hints = Hints {
        label: None,
        terms: &terms,
        msgs: 12.0,
        chats: 3.0,
    };
    let composed = extractive(&context(), &hints);
    assert_eq!(composed.title, "банк");
    assert!(composed.body.contains("12") && composed.body.contains('3'));
    assert_eq!(composed.links, vec!["https://t.me/pub/1".to_string()]);
    assert_eq!(composed.rubric, "Главное");
    assert!(!composed.body.contains("документы"));
}

#[test]
fn the_extractive_title_prefers_the_label_and_has_a_default() {
    let hints = Hints {
        label: Some("Тема дня"),
        terms: &[],
        msgs: 1.0,
        chats: 0.0,
    };
    assert_eq!(extractive(&context(), &hints).title, "Тема дня");
    let bare = Hints {
        label: None,
        terms: &[],
        msgs: 1.0,
        chats: 0.0,
    };
    assert_eq!(extractive(&context(), &bare).title, "Обсуждение");
}
