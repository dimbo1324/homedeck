mod support;

use std::sync::Arc;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use pretty_assertions::assert_eq;
use serde_json::json;
use server_common::api::DigestItemView;
use server_common::config::SpendingConfig;
use server_common::events::DigestRewriteJob;
use server_common::ids::new_event_id;
use server_common::spending::{Spending, SpendingLedger, UsageRecord, day_of};
use server_db::spending::PgSpending;
use server_digest::{DigestError, build, rewrite};
use support::*;

const PRIVATE_TEXT: &str =
    "Нужно срочно сдать документы на вид на жительство до конца месяца в центральном отделении";

async fn seed_public(world: &World) {
    add_chat(&world.pool, 1, Some("pubchat"), false).await;
    add_thread(
        &world.pool,
        1,
        101,
        &[
            "обсуждение открытия счетов в банках",
            "кто уже открывал счёт без внж",
            "нужен только паспорт",
        ],
    )
    .await;
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_draft_is_built_with_public_links_only_and_no_mentions_or_numbers() {
    let world = world().await;
    seed_public(&world).await;
    mock_item(
        &world.llm,
        json!({
            "title": "Открытие счетов",
            "body": "Обсуждали открытие счетов. Пишите @someone или звоните +598 99 123 456",
            "links": ["https://t.me/pubchat/101", "https://t.me/pubchat/999", "https://evil.example/x"],
            "rubric": "Банки и деньги",
        }),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Недельный дайджест", "order": [1], "rubrics": {"1": "Документы"}}),
    )
    .await;

    let id = build(&world.deps, &job(), &new_event_id()).await.unwrap();

    assert_eq!(status_of(&world.pool, id).await, "draft");
    let items = digest_items(&world.pool, id).await;
    assert_eq!(items.len(), 1);
    let view: DigestItemView = serde_json::from_value(items[0].clone()).unwrap();
    assert_eq!(view.links, vec!["https://t.me/pubchat/101".to_string()]);
    assert_eq!(view.rubric, "Документы");
    assert!(!view.body.contains('@') && !view.body.contains("123 456"));
    assert_eq!(items[0]["chat_ids"], json!([1]));
    assert!(items[0]["features"]["msgs"].as_f64().unwrap() >= 3.0);
    assert_eq!(items[0]["members"].as_array().unwrap().len(), 3);
    let (content, model): (String, String) =
        sqlx::query_as("SELECT content_md, model FROM digests WHERE id = $1")
            .bind(id)
            .fetch_one(&world.pool)
            .await
            .unwrap();
    assert!(content.starts_with("# Недельный дайджест"));
    assert_eq!(model, "test-model");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_local_only_chat_is_summarised_by_the_local_alias_only() {
    let world = world().await;
    add_chat(&world.pool, 2, None, true).await;
    add_thread(
        &world.pool,
        2,
        201,
        &["закрытое обсуждение документов", "ещё одно сообщение"],
    )
    .await;
    mock_item(&world.llm, json!({"title": "Документы", "body": "Обсуждали документы.", "links": [], "rubric": "Документы"})).await;
    mock_editorial(
        &world.llm,
        json!({"title": "Дайджест", "order": [1], "rubrics": {}}),
    )
    .await;

    build(&world.deps, &job(), &new_event_id()).await.unwrap();

    let all = world.llm.received_requests().await.unwrap();
    assert!(all.len() >= 2);
    for request in all {
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(body["model"], "smart-local");
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn without_a_local_model_a_private_chat_alone_reaches_no_model() {
    let world = world_on(false).await;
    add_chat(&world.pool, 2, None, true).await;
    add_thread(
        &world.pool,
        2,
        201,
        &["закрытое обсуждение документов", "ещё одно сообщение"],
    )
    .await;

    let error = build(&world.deps, &job(), &new_event_id())
        .await
        .unwrap_err();

    assert!(matches!(error, DigestError::NothingToReport));
    assert!(world.llm.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn without_a_local_model_a_private_chat_is_left_out_and_the_public_one_is_built() {
    let world = world_on(false).await;
    seed_public(&world).await;
    add_chat(&world.pool, 2, None, true).await;
    add_thread(
        &world.pool,
        2,
        201,
        &["закрытое обсуждение документов", "ещё одно сообщение"],
    )
    .await;
    mock_item(
        &world.llm,
        json!({"title": "Счета", "body": "Обсуждали счета.", "links": [], "rubric": "Банки и деньги"}),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Дайджест", "order": [1], "rubrics": {}}),
    )
    .await;

    build(&world.deps, &job(), &new_event_id()).await.unwrap();

    for request in world.llm.received_requests().await.unwrap() {
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(body["model"], "smart");
        assert!(!body.to_string().contains("закрытое обсуждение"));
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_public_chat_uses_the_smart_alias() {
    let world = world().await;
    seed_public(&world).await;
    mock_item(
        &world.llm,
        json!({"title": "З", "body": "Т", "links": [], "rubric": "Главное"}),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Д", "order": [1], "rubrics": {}}),
    )
    .await;
    build(&world.deps, &job(), &new_event_id()).await.unwrap();
    for request in world.llm.received_requests().await.unwrap() {
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(body["model"], "smart");
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn copying_a_private_chat_is_retried_stricter_then_replaced_by_an_extractive_item() {
    let world = world().await;
    add_chat(&world.pool, 3, None, false).await;
    add_thread(
        &world.pool,
        3,
        301,
        &[PRIVATE_TEXT, "второе сообщение обсуждения документов"],
    )
    .await;
    let copied = "Сказали, что нужно срочно сдать документы на вид на жительство до конца месяца";
    mock_item(
        &world.llm,
        json!({"title": "Документы", "body": copied, "links": [], "rubric": "Документы"}),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Дайджест", "order": [1], "rubrics": {}}),
    )
    .await;

    let id = build(&world.deps, &job(), &new_event_id()).await.unwrap();

    let item_requests = requests_with(&world.llm, ITEM_MARK).await;
    assert_eq!(item_requests.len(), 2);
    assert!(
        !item_requests[0]
            .to_string()
            .contains("Paraphrase completely")
    );
    assert!(
        item_requests[1]
            .to_string()
            .contains("Paraphrase completely")
    );
    let items = digest_items(&world.pool, id).await;
    let body = items[0]["body"].as_str().unwrap();
    assert!(body.starts_with("Тема обсуждалась"));
    assert!(!body.contains("вид на жительство"));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_failing_editorial_pass_falls_back_to_the_period_title_and_item_rubrics() {
    let world = world().await;
    seed_public(&world).await;
    mock_item(
        &world.llm,
        json!({"title": "З", "body": "Т", "links": [], "rubric": "Банки и деньги"}),
    )
    .await;
    wiremock::Mock::given(wiremock::matchers::method("POST"))
        .and(wiremock::matchers::body_string_contains(EDITOR_MARK))
        .respond_with(wiremock::ResponseTemplate::new(500))
        .mount(&world.llm)
        .await;

    let id = build(&world.deps, &job(), &new_event_id()).await.unwrap();

    let content: String = sqlx::query_scalar("SELECT content_md FROM digests WHERE id = $1")
        .bind(id)
        .fetch_one(&world.pool)
        .await
        .unwrap();
    assert!(content.starts_with("# Дайджест 01.12 – 08.12"));
    assert_eq!(
        digest_items(&world.pool, id).await[0]["rubric"],
        "Банки и деньги"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_unreachable_model_fails_the_digest_and_raises_the_alert() {
    let world = world().await;
    seed_public(&world).await;
    wiremock::Mock::given(wiremock::matchers::method("POST"))
        .respond_with(wiremock::ResponseTemplate::new(500))
        .mount(&world.llm)
        .await;

    let error = build(&world.deps, &job(), &new_event_id())
        .await
        .unwrap_err();

    assert!(matches!(error, DigestError::Llm(_)) && error.is_transient());
    let (status, message): (String, Option<String>) =
        sqlx::query_as("SELECT status, error FROM digests ORDER BY id DESC LIMIT 1")
            .fetch_one(&world.pool)
            .await
            .unwrap();
    assert_eq!(status, "failed");
    assert!(message.is_some_and(|m| !m.is_empty()));
    let stream = world
        .deps
        .bus
        .jetstream()
        .get_stream("ALERT")
        .await
        .unwrap();
    assert!(stream.cached_info().state.messages >= 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn nothing_to_report_fails_without_a_retry() {
    let world = world().await;
    add_chat(&world.pool, 1, Some("pubchat"), false).await;
    let error = build(&world.deps, &job(), &new_event_id())
        .await
        .unwrap_err();
    assert!(matches!(error, DigestError::NothingToReport) && !error.is_transient());
    assert_eq!(status_of(&world.pool, 1).await, "failed");
}

async fn two_item_digest(world: &World) -> i64 {
    add_chat(&world.pool, 1, Some("pubchat"), false).await;
    add_thread(
        &world.pool,
        1,
        101,
        &["первое обсуждение счетов", "ответ про счета", "ещё ответ"],
    )
    .await;
    add_thread(
        &world.pool,
        1,
        201,
        &[
            "второе обсуждение документов",
            "ответ про документы",
            "ещё ответ про них",
        ],
    )
    .await;
    mock_item(
        &world.llm,
        json!({"title": "Старый", "body": "Старое тело.", "links": [], "rubric": "Главное"}),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Дайджест", "order": [1, 2], "rubrics": {}}),
    )
    .await;
    build(&world.deps, &job(), &new_event_id()).await.unwrap()
}

async fn digests(world: &World) -> Vec<(i64, String)> {
    sqlx::query_as("SELECT id, status FROM digests ORDER BY id")
        .fetch_all(&world.pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_same_job_delivered_again_keeps_the_draft_and_its_text() {
    let world = world().await;
    seed_public(&world).await;
    mock_item(
        &world.llm,
        json!({"title": "Счета", "body": "Обсуждали счета.", "links": [], "rubric": "Главное"}),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Дайджест", "order": [1], "rubrics": {}}),
    )
    .await;
    let first = build(&world.deps, &job(), "job-1").await.unwrap();
    let calls = world.llm.received_requests().await.unwrap().len();

    let second = build(&world.deps, &job(), "job-1").await.unwrap();

    assert_eq!(second, first);
    assert_eq!(digests(&world).await, vec![(first, "draft".to_string())]);
    assert_eq!(world.llm.received_requests().await.unwrap().len(), calls);

    sqlx::query("UPDATE digests SET status = 'rejected' WHERE id = $1")
        .bind(first)
        .execute(&world.pool)
        .await
        .unwrap();
    assert_eq!(build(&world.deps, &job(), "job-1").await.unwrap(), first);
    assert_eq!(digests(&world).await, vec![(first, "rejected".to_string())]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_job_that_failed_is_retried_on_its_own_row() {
    let world = world().await;
    build(&world.deps, &job(), "job-1").await.unwrap_err();
    seed_public(&world).await;
    mock_item(
        &world.llm,
        json!({"title": "Счета", "body": "Обсуждали счета.", "links": [], "rubric": "Главное"}),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Дайджест", "order": [1], "rubrics": {}}),
    )
    .await;

    let id = build(&world.deps, &job(), "job-1").await.unwrap();

    assert_eq!(digests(&world).await, vec![(id, "draft".to_string())]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn rewriting_one_item_changes_only_that_item_and_never_renumbers() {
    let world = world().await;
    let id = two_item_digest(&world).await;
    world.llm.reset().await;
    mock_item(
        &world.llm,
        json!({"title": "Новый", "body": "Новое тело.", "links": [], "rubric": "Документы"}),
    )
    .await;

    rewrite(
        &world.deps,
        &DigestRewriteJob {
            digest_id: id,
            item_no: Some(2),
            instructions: Some("короче".to_string()),
            requested_by: "test".to_string(),
        },
    )
    .await
    .unwrap();

    let items = digest_items(&world.pool, id).await;
    assert_eq!(
        (items[0]["no"].as_u64(), items[0]["title"].as_str()),
        (Some(1), Some("Старый"))
    );
    assert_eq!(
        (items[1]["no"].as_u64(), items[1]["title"].as_str()),
        (Some(2), Some("Новый"))
    );
    let requests = requests_with(&world.llm, ITEM_MARK).await;
    assert_eq!(requests.len(), 1);
    assert!(requests[0].to_string().contains("короче"));
    assert_eq!(status_of(&world.pool, id).await, "draft");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn rewriting_the_whole_digest_keeps_removed_items_removed() {
    let world = world().await;
    let id = two_item_digest(&world).await;
    sqlx::query("UPDATE digests SET items = jsonb_set(items, '{0,removed}', 'true') WHERE id = $1")
        .bind(id)
        .execute(&world.pool)
        .await
        .unwrap();
    world.llm.reset().await;
    mock_item(
        &world.llm,
        json!({"title": "Новый", "body": "Новое тело.", "links": [], "rubric": "Главное"}),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Новый заголовок", "order": [2, 1], "rubrics": {"2": "Документы"}}),
    )
    .await;

    rewrite(
        &world.deps,
        &DigestRewriteJob {
            digest_id: id,
            item_no: None,
            instructions: None,
            requested_by: "test".to_string(),
        },
    )
    .await
    .unwrap();

    let items = digest_items(&world.pool, id).await;
    assert_eq!(
        (items[0]["removed"].as_bool(), items[0]["title"].as_str()),
        (Some(true), Some("Старый"))
    );
    assert_eq!(
        (
            items[1]["no"].as_u64(),
            items[1]["title"].as_str(),
            items[1]["rubric"].as_str()
        ),
        (Some(2), Some("Новый"), Some("Документы"))
    );
    let content: String = sqlx::query_scalar("SELECT content_md FROM digests WHERE id = $1")
        .bind(id)
        .fetch_one(&world.pool)
        .await
        .unwrap();
    assert!(content.starts_with("# Новый заголовок"));
    assert!(!content.contains("Старый"));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_published_digest_or_a_missing_item_cannot_be_rewritten() {
    let world = world().await;
    let id = two_item_digest(&world).await;
    let job = |item_no| DigestRewriteJob {
        digest_id: id,
        item_no,
        instructions: None,
        requested_by: "test".to_string(),
    };
    assert!(matches!(
        rewrite(&world.deps, &job(Some(9))).await,
        Err(DigestError::Invalid(_))
    ));
    assert!(matches!(
        rewrite(
            &world.deps,
            &DigestRewriteJob {
                digest_id: 999,
                item_no: None,
                instructions: None,
                requested_by: "t".into()
            }
        )
        .await,
        Err(DigestError::NotFound(999))
    ));
    sqlx::query("UPDATE digests SET status = 'published' WHERE id = $1")
        .bind(id)
        .execute(&world.pool)
        .await
        .unwrap();
    assert!(matches!(
        rewrite(&world.deps, &job(None)).await,
        Err(DigestError::Invalid(_))
    ));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn with_the_paid_alias_at_its_limit_the_items_are_written_by_the_small_chain() {
    let mut world = world_on(false).await;
    seed_public(&world).await;
    let ledger = Arc::new(PgSpending(world.pool.clone()));
    ledger
        .add_usage(&UsageRecord {
            day: day_of(Timestamp::now(), &TimeZone::UTC),
            alias: "smart".to_string(),
            model: "paid-model".to_string(),
            tokens_in: 1000,
            tokens_out: 0,
            estimated: false,
        })
        .await
        .unwrap();
    let config = SpendingConfig {
        paid_aliases: vec!["smart".to_string()],
        daily_tokens: 1000,
        ..SpendingConfig::default()
    };
    world.deps.llm =
        world
            .deps
            .llm
            .clone()
            .with_spending(Spending::new(config, TimeZone::UTC, ledger));
    mock_item(
        &world.llm,
        json!({
            "title": "Открытие счетов", "body": "Обсуждали открытие счетов.",
            "links": [], "rubric": "Банки и деньги",
        }),
    )
    .await;
    mock_editorial(
        &world.llm,
        json!({"title": "Недельный дайджест", "order": [1], "rubrics": {}}),
    )
    .await;

    let id = build(&world.deps, &job(), &new_event_id()).await.unwrap();

    assert_eq!(status_of(&world.pool, id).await, "draft");
    let items = digest_items(&world.pool, id).await;
    assert_eq!(items[0]["title"], "Открытие счетов");
    for mark in [ITEM_MARK, EDITOR_MARK] {
        let requests = requests_with(&world.llm, mark).await;
        assert!(!requests.is_empty(), "{mark}");
        assert!(
            requests.iter().all(|body| body["model"] == "small"),
            "{mark}"
        );
    }
}
