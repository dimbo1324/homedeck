use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use server_common::subjects;

use super::harness::{Harness, eventually};
use crate::digests::auto;

fn items() -> Value {
    json!([
        { "no": 1, "rubric": "Главное", "title": "Новые правила", "body": "Срок вырос.", "links": ["https://t.me/uy_docs/10"], "score": 3.0, "removed": false },
        { "no": 2, "rubric": "Банки и деньги", "title": "Комиссии", "body": "Wise снизил.", "links": [], "score": 2.0, "removed": false }
    ])
}

async fn insert(harness: &Harness, status: &str) -> i64 {
    let content = "# Дайджест\n\n_8–14 декабря_\n\n## Главное\n\n**1. Новые правила**\n\nСрок вырос.\n- https://t.me/uy_docs/10\n\n## Банки и деньги\n\n**2. Комиссии**\n\nWise снизил.\n";
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO digests (period_from, period_to, target_chat, status, content_md, items, requested_by)
         VALUES (now() - interval '7 days', now(), '@my_channel', $1, $2, $3, 'scheduler') RETURNING id",
    )
    .bind(status)
    .bind(content)
    .bind(items())
    .fetch_one(harness.pool())
    .await
    .expect("a digest");
    id
}

async fn status_of(harness: &Harness, id: i64) -> String {
    let (status,): (String,) = sqlx::query_as("SELECT status FROM digests WHERE id = $1")
        .bind(id)
        .fetch_one(harness.pool())
        .await
        .expect("a status");
    status
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn digests_are_listed_filtered_and_read() {
    let harness = Harness::start().await;
    let draft = insert(&harness, "draft").await;
    insert(&harness, "rejected").await;
    let (_, all) = harness.get("/v1/digests").await;
    assert_eq!(all.as_array().expect("an array").len(), 2);
    let (_, drafts) = harness.get("/v1/digests?status=draft").await;
    assert_eq!(drafts.as_array().expect("an array").len(), 1);
    assert_eq!(
        harness.get("/v1/digests?status=limbo").await.0,
        StatusCode::BAD_REQUEST
    );
    let (status, one) = harness.get(&format!("/v1/digests/{draft}")).await;
    assert_eq!(
        (
            status,
            one["status"].as_str(),
            one["items"].as_array().map(Vec::len)
        ),
        (StatusCode::OK, Some("draft"), Some(2))
    );
    assert_eq!(
        harness.get("/v1/digests/999999").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_rendering_is_telegram_html_without_a_telegraph_page_when_short() {
    let harness = Harness::start().await;
    let id = insert(&harness, "draft").await;
    let (status, rendering) = harness.get(&format!("/v1/digests/{id}/rendering")).await;
    assert_eq!(status, StatusCode::OK);
    let parts = rendering["parts_html"].as_array().expect("parts");
    assert_eq!(parts.len(), 1);
    let html = parts[0].as_str().expect("html");
    assert!(html.contains("<b>Дайджест</b>") && html.contains("<b>1. Новые правила</b>"));
    assert!(rendering["telegraph_nodes"].is_null());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn removing_an_item_rerenders_the_text_without_a_model_call() {
    let harness = Harness::start().await;
    let id = insert(&harness, "draft").await;
    let (status, view) = harness
        .post(&format!("/v1/digests/{id}/items/2/remove"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["items"][1]["removed"], true);
    let text = view["content_md"].as_str().expect("text");
    assert!(
        !text.contains("Комиссии")
            && text.contains("Новые правила")
            && text.starts_with("# Дайджест")
    );
    assert_eq!(
        harness
            .post(&format!("/v1/digests/{id}/items/99/remove"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let approved = insert(&harness, "approved").await;
    assert_eq!(
        harness
            .post(&format!("/v1/digests/{approved}/items/1/remove"), None)
            .await
            .0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn editing_the_text_updates_items_and_refuses_text_that_loses_the_format() {
    let harness = Harness::start().await;
    let id = insert(&harness, "draft").await;
    let edited =
        "# Дайджест\n\n_8–14 декабря_\n\n## Главное\n\n**1. Новый заголовок**\n\nСрок вырос ещё.\n";
    let (status, view) = harness
        .call(
            Method::PUT,
            &format!("/v1/digests/{id}/content"),
            "tg:1",
            Some("bot"),
            Some(json!({ "content_md": edited })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["items"][0]["title"], "Новый заголовок");
    assert_eq!(view["items"][1]["removed"], true);
    let (status, body) = harness
        .call(
            Method::PUT,
            &format!("/v1/digests/{id}/content"),
            "tg:1",
            Some("bot"),
            Some(json!({ "content_md": "просто текст" })),
        )
        .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (StatusCode::BAD_REQUEST, Some("bad_request"))
    );
    let rejected = insert(&harness, "rejected").await;
    let (status, _) = harness
        .call(
            Method::PUT,
            &format!("/v1/digests/{rejected}/content"),
            "tg:1",
            Some("bot"),
            Some(json!({ "content_md": edited })),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn feedback_is_kept_once_per_actor_and_item() {
    let harness = Harness::start().await;
    let id = insert(&harness, "draft").await;
    let path = format!("/v1/digests/{id}/feedback");
    assert_eq!(
        harness
            .post(&path, Some(json!({ "item_no": 1, "verdict": "up" })))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        harness
            .post(&path, Some(json!({ "item_no": 1, "verdict": "down" })))
            .await
            .0,
        StatusCode::OK
    );
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT verdict FROM digest_feedback WHERE digest_id = $1")
            .bind(id)
            .fetch_all(harness.pool())
            .await
            .expect("rows");
    assert_eq!(rows, vec![("down".to_string(),)]);
    assert_eq!(
        harness
            .post(&path, Some(json!({ "item_no": 1, "verdict": "meh" })))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        harness
            .post(&path, Some(json!({ "item_no": 9, "verdict": "up" })))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn approving_announces_it_and_may_be_repeated_but_not_after_a_rejection() {
    let harness = Harness::start().await;
    let id = insert(&harness, "draft").await;
    let (status, view) = harness
        .post(&format!("/v1/digests/{id}/approve"), None)
        .await;
    assert_eq!(
        (
            status,
            view["status"].as_str(),
            view["decided_at"].is_null()
        ),
        (StatusCode::OK, Some("approved"), false)
    );
    let event = eventually(|| async {
        harness
            .last_event("DIGEST", subjects::DIGEST_APPROVED)
            .await
    })
    .await;
    assert_eq!(event["payload"]["digest_id"], id);
    assert_eq!(event["payload"]["target"], "@my_channel");
    assert_eq!(
        harness
            .post(&format!("/v1/digests/{id}/approve"), None)
            .await
            .0,
        StatusCode::OK
    );
    let (status, _) = harness
        .post(&format!("/v1/digests/{id}/reject"), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = harness
        .post(&format!("/v1/digests/{id}/approve"), None)
        .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (StatusCode::CONFLICT, Some("conflict"))
    );
    assert_eq!(
        harness.post("/v1/digests/999999/approve", None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn publishing_stamps_the_time_and_rejecting_keeps_a_copy_of_the_text() {
    let harness = Harness::start().await;
    let id = insert(&harness, "draft").await;
    let (status, view) = harness
        .post(&format!("/v1/digests/{id}/publish"), None)
        .await;
    assert_eq!(
        (status, view["publish_at"].is_null()),
        (StatusCode::OK, false)
    );
    let other = insert(&harness, "draft").await;
    let (status, view) = harness
        .post(&format!("/v1/digests/{other}/reject"), None)
        .await;
    assert_eq!(
        (status, view["status"].as_str()),
        (StatusCode::OK, Some("rejected"))
    );
    let dir = harness.dir.path().join("exports/digests");
    let names: Vec<String> = std::fs::read_dir(&dir)
        .expect("the export directory")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert!(
        names
            .iter()
            .any(|name| name.ends_with(&format!("_{other}_rejected.md"))),
        "{names:?}"
    );
    let event = eventually(|| async {
        harness
            .last_event("DIGEST", subjects::DIGEST_REJECTED)
            .await
    })
    .await;
    assert_eq!(event["payload"]["digest_id"], other);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_bots_report_marks_it_published_and_writes_the_copy() {
    let harness = Harness::start().await;
    let draft = insert(&harness, "draft").await;
    let (status, _) = harness
        .post(
            &format!("/v1/digests/{draft}/published"),
            Some(json!({ "message_ids": [5], "telegraph_url": null })),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "only an approved digest can have been posted"
    );
    harness
        .post(&format!("/v1/digests/{draft}/approve"), None)
        .await;
    let path = format!("/v1/digests/{draft}/published");
    assert_eq!(
        harness
            .post(&path, Some(json!({ "message_ids": [] })))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let insecure = json!({ "message_ids": [1], "telegraph_url": "http://telegra.ph/x" });
    assert_eq!(
        harness.post(&path, Some(insecure)).await.0,
        StatusCode::BAD_REQUEST
    );
    let good =
        json!({ "message_ids": [11, 12], "telegraph_url": "https://telegra.ph/digest-12-14" });
    let (status, view) = harness.post(&path, Some(good.clone())).await;
    assert_eq!(
        (
            status,
            view["status"].as_str(),
            view["published_ids"].clone()
        ),
        (StatusCode::OK, Some("published"), json!([11, 12]))
    );
    assert_eq!(view["telegraph_url"], "https://telegra.ph/digest-12-14");
    assert_eq!(
        harness.post(&path, Some(good)).await.0,
        StatusCode::OK,
        "a repeated report is accepted"
    );
    let copy = std::fs::read_dir(harness.dir.path().join("exports/digests"))
        .expect("the export directory")
        .any(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .ends_with(&format!("_{draft}.md"))
        });
    assert!(copy);
    assert!(
        eventually(|| async {
            harness
                .last_event("DIGEST", subjects::DIGEST_PUBLISHED)
                .await
        })
        .await["payload"]["digest_id"]
            == draft
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_rewrite_is_a_job_for_a_draft_only() {
    let harness = Harness::start().await;
    let id = insert(&harness, "draft").await;
    let (status, body) = harness
        .post(
            &format!("/v1/digests/{id}/rewrite"),
            Some(json!({ "item_no": 1, "instructions": "короче" })),
        )
        .await;
    assert_eq!(
        (status, body["accepted"].as_bool()),
        (StatusCode::OK, Some(true))
    );
    let job = harness
        .last_event("JOBS", subjects::JOB_DIGEST_REWRITE)
        .await
        .expect("a job");
    assert_eq!(
        (
            job["payload"]["digest_id"].as_i64(),
            job["payload"]["item_no"].as_u64()
        ),
        (Some(id), Some(1))
    );
    assert_eq!(job["payload"]["requested_by"], "tg:1");
    assert_eq!(
        harness
            .post(
                &format!("/v1/digests/{id}/rewrite"),
                Some(json!({ "item_no": 9 }))
            )
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let approved = insert(&harness, "approved").await;
    assert_eq!(
        harness
            .post(&format!("/v1/digests/{approved}/rewrite"), Some(json!({})))
            .await
            .0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn building_a_digest_resolves_the_period_and_needs_a_target() {
    let harness = Harness::start().await;
    let (status, _) = harness.post("/v1/digests", Some(json!({}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "no target and no default");
    let (status, body) = harness
        .post(
            "/v1/digests",
            Some(json!({ "target": "@chan", "period": "week", "chat_tags": ["Banks"] })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["job_id"].is_string());
    let job = harness
        .last_event("JOBS", subjects::JOB_DIGEST_BUILD)
        .await
        .expect("a job");
    assert_eq!(job["payload"]["target"], "@chan");
    assert_eq!(job["payload"]["chat_tags"], json!(["banks"]));
    let from: jiff::Timestamp = job["payload"]["period_from"]
        .as_str()
        .expect("a time")
        .parse()
        .expect("an instant");
    let to: jiff::Timestamp = job["payload"]["period_to"]
        .as_str()
        .expect("a time")
        .parse()
        .expect("an instant");
    assert_eq!(to.as_second() - from.as_second(), 7 * 86_400);
    assert_eq!(
        harness
            .post(
                "/v1/digests",
                Some(json!({ "target": "@c", "period": "gibberish words" }))
            )
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        harness
            .post(
                "/v1/digests",
                Some(json!({ "target": "@c", "chats": ["@nobody"] }))
            )
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    harness
        .call(
            Method::PATCH,
            "/v1/settings",
            "cli",
            Some("cli"),
            Some(json!({ "default_target": "@fallback" })),
        )
        .await;
    assert_eq!(
        harness.post("/v1/digests", Some(json!({}))).await.0,
        StatusCode::OK
    );
    assert_eq!(
        harness
            .last_event("JOBS", subjects::JOB_DIGEST_BUILD)
            .await
            .expect("a job")["payload"]["target"],
        "@fallback"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_mode_needs_confirmation_to_become_auto_and_leaving_it_forgets_pending_times() {
    let harness = Harness::start().await;
    let (_, mode) = harness.get("/v1/digests/mode").await;
    assert_eq!(
        (
            mode["mode"].as_str(),
            mode["auto_publish_after_hours"].as_u64()
        ),
        (Some("manual"), Some(6))
    );
    let put = |body: Value, query: &str| {
        let harness = &harness;
        let query = query.to_string();
        async move {
            harness
                .call(
                    Method::PUT,
                    &format!("/v1/digests/mode{query}"),
                    "tg:1",
                    Some("bot"),
                    Some(body),
                )
                .await
        }
    };
    assert_eq!(
        put(json!({ "mode": "auto" }), "").await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        put(
            json!({ "mode": "auto", "auto_publish_after_hours": 0, "confirm": true }),
            ""
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        put(
            json!({ "mode": "auto", "auto_publish_after_hours": 169, "confirm": true }),
            ""
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    let (status, mode) = put(
        json!({ "mode": "auto", "auto_publish_after_hours": 2 }),
        "?confirm=true",
    )
    .await;
    assert_eq!(
        (
            status,
            mode["mode"].as_str(),
            mode["auto_publish_after_hours"].as_u64()
        ),
        (StatusCode::OK, Some("auto"), Some(2))
    );
    assert_eq!(
        put(json!({ "mode": "auto" }), "").await.0,
        StatusCode::OK,
        "already auto: no confirmation"
    );
    let id = insert(&harness, "draft").await;
    sqlx::query("UPDATE digests SET publish_at = now() + interval '1 hour' WHERE id = $1")
        .bind(id)
        .execute(harness.pool())
        .await
        .expect("scheduled");
    assert_eq!(put(json!({ "mode": "manual" }), "").await.0, StatusCode::OK);
    let (publish_at,): (Option<jiff_sqlx::Timestamp>,) =
        sqlx::query_as("SELECT publish_at FROM digests WHERE id = $1")
            .bind(id)
            .fetch_one(harness.pool())
            .await
            .expect("a row");
    assert!(publish_at.is_none());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn in_auto_mode_a_new_draft_gets_a_publish_time_from_the_consumer() {
    let harness = Harness::start().await;
    harness
        .call(
            Method::PUT,
            "/v1/digests/mode?confirm=true",
            "tg:1",
            Some("bot"),
            Some(json!({ "mode": "auto", "auto_publish_after_hours": 3 })),
        )
        .await;
    let id = insert(&harness, "draft").await;
    tokio::spawn(auto::run_draft_consumer(harness.state.clone()));
    let event = json!({
        "digest_id": id, "status": "draft", "target": "@my_channel",
        "period_from": "2026-12-07T00:00:00Z", "period_to": "2026-12-14T00:00:00Z"
    });
    harness
        .state
        .bus
        .emit(subjects::DIGEST_DRAFT, subjects::DIGEST_DRAFT, event)
        .await
        .expect("emitted");
    let seconds = eventually(|| async {
        let (value,): (Option<f64>,) = sqlx::query_as(
            "SELECT EXTRACT(EPOCH FROM publish_at - now())::float8 FROM digests WHERE id = $1",
        )
        .bind(id)
        .fetch_one(harness.pool())
        .await
        .expect("a row");
        value
    })
    .await;
    assert!(
        (3.0 * 3600.0 - 60.0..=3.0 * 3600.0 + 5.0).contains(&seconds),
        "{seconds}"
    );
    harness.state.cancel.cancel();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_auto_loop_approves_due_drafts_only_in_auto_mode_and_never_a_rejected_one() {
    let harness = Harness::start().await;
    let due = insert(&harness, "draft").await;
    let rejected = insert(&harness, "rejected").await;
    for id in [due, rejected] {
        sqlx::query("UPDATE digests SET publish_at = now() - interval '1 minute' WHERE id = $1")
            .bind(id)
            .execute(harness.pool())
            .await
            .expect("scheduled");
    }
    auto::publish_due(&harness.state).await.expect("a pass");
    assert_eq!(
        status_of(&harness, due).await,
        "draft",
        "manual mode publishes nothing on its own"
    );
    harness
        .call(
            Method::PUT,
            "/v1/digests/mode?confirm=true",
            "tg:1",
            Some("bot"),
            Some(json!({ "mode": "auto" })),
        )
        .await;
    sqlx::query("UPDATE digests SET publish_at = now() - interval '1 minute' WHERE id = $1")
        .bind(due)
        .execute(harness.pool())
        .await
        .expect("scheduled");
    auto::publish_due(&harness.state).await.expect("a pass");
    assert_eq!(status_of(&harness, due).await, "approved");
    assert_eq!(status_of(&harness, rejected).await, "rejected");
    let (decided_by,): (Option<String>,) =
        sqlx::query_as("SELECT decided_by FROM digests WHERE id = $1")
            .bind(due)
            .fetch_one(harness.pool())
            .await
            .expect("a row");
    assert_eq!(decided_by.as_deref(), Some("system:auto"));
    let event = eventually(|| async {
        harness
            .last_event("DIGEST", subjects::DIGEST_APPROVED)
            .await
    })
    .await;
    assert_eq!(event["payload"]["digest_id"], due);
    assert!(
        harness
            .audit_rows()
            .await
            .iter()
            .any(|row| row.2 == "digest.auto_approve")
    );
}
