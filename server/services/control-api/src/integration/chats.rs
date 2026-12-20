use axum::http::{Method, StatusCode};
use serde_json::json;
use server_db::chats;

use super::harness::{Collector, Harness, always_done, eventually};
use crate::library_sync;

async fn add(harness: &Harness, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
    harness.post("/v1/chats", Some(body)).await
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn adding_a_public_chat_writes_the_library_and_the_database() {
    let harness = Harness::start().await;
    let (status, view) = add(
        &harness,
        json!({ "reference": "@uy_bancos", "name": "Bancos", "tags": ["Banks", "uy"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(view["reference"], "@uy_bancos");
    assert_eq!(view["name"], "Bancos");
    assert_eq!(view["local_only"], false);
    assert_eq!(view["tags"], json!(["banks", "uy"]));
    let toml = std::fs::read_to_string(harness.dir.path().join("config/chats.toml"))
        .expect("the library file");
    assert!(toml.contains("@uy_bancos"));
    let rows = chats::library(harness.pool()).await.expect("rows");
    assert_eq!(rows.len(), 1);
    let (added_by,): (String,) = sqlx::query_as("SELECT added_by FROM library_entries")
        .fetch_one(harness.pool())
        .await
        .expect("the entry");
    assert_eq!(added_by, "tg:1");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_invitation_link_defaults_to_local_only_and_its_hash_is_stored_nowhere_but_the_file() {
    let harness = Harness::start().await;
    let invite = "https://t.me/+SecretInviteHash99";
    let (status, view) = add(&harness, json!({ "reference": invite })).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(view["local_only"], true);
    assert!(!view.to_string().contains("SecretInviteHash99"));
    let rows = chats::library(harness.pool()).await.expect("rows");
    assert!(!format!("{rows:?}").contains("SecretInviteHash99"));
    let audit = harness.audit_rows().await;
    assert!(!format!("{audit:?}").contains("SecretInviteHash99"));
    let (_, forced) = add(
        &harness,
        json!({ "reference": "https://t.me/+AnotherHash12345", "local_only": false }),
    )
    .await;
    assert_eq!(forced["local_only"], false);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn adding_the_same_chat_twice_is_a_conflict_and_bad_references_are_refused() {
    let harness = Harness::start().await;
    assert_eq!(
        add(&harness, json!({ "reference": "@a_chat" })).await.0,
        StatusCode::CREATED
    );
    assert_eq!(
        add(&harness, json!({ "reference": "https://t.me/A_Chat" }))
            .await
            .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        add(&harness, json!({ "reference": "  " })).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        add(&harness, json!({ "reference": "@x", "tags": ["bad tag"] }))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        add(&harness, json!({ "reference": "@y", "lang_hint": "12" }))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_key_may_be_a_reference_a_name_in_any_case_or_a_chat_id() {
    let harness = Harness::start().await;
    add(
        &harness,
        json!({ "reference": "@uy_bancos", "name": "Bancos UY" }),
    )
    .await;
    let key = chats::ref_key("@uy_bancos");
    chats::resolve_library_entry(harness.pool(), &key, Some(-1_001_234), "found")
        .await
        .expect("resolved");

    for path in [
        "/v1/chats/%40uy_bancos",
        "/v1/chats/bancos%20uy",
        "/v1/chats/-1001234",
        "/v1/chats/https%3A%2F%2Ft.me%2FUy_Bancos",
    ] {
        let (status, view) = harness
            .call(
                Method::PATCH,
                path,
                "tg:1",
                Some("bot"),
                Some(json!({ "tags": ["seen"] })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(view["chat_id"], -1_001_234, "{path}");
    }
    let (status, _) = harness
        .call(
            Method::PATCH,
            "/v1/chats/nobody",
            "tg:1",
            Some("bot"),
            Some(json!({ "tags": ["x"] })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = harness
        .call(
            Method::PATCH,
            "/v1/chats/-5",
            "tg:1",
            Some("bot"),
            Some(json!({ "tags": ["x"] })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn updating_a_chat_changes_the_file_and_both_tables_together() {
    let harness = Harness::start().await;
    add(&harness, json!({ "reference": "@uy_bancos" })).await;
    let key = chats::ref_key("@uy_bancos");
    chats::resolve_library_entry(harness.pool(), &key, Some(-77), "found")
        .await
        .expect("resolved");
    let (status, view) = harness
        .call(
            Method::PATCH,
            "/v1/chats/-77",
            "cli",
            Some("cli"),
            Some(json!({ "local_only": true, "enabled": false, "name": "Renamed", "lang_hint": "es", "tags": ["a"] })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (view["local_only"].as_bool(), view["enabled"].as_bool()),
        (Some(true), Some(false))
    );
    assert_eq!(view["name"], "Renamed");
    let toml = std::fs::read_to_string(harness.dir.path().join("config/chats.toml"))
        .expect("the library file");
    assert!(toml.contains("enabled = false") && toml.contains("Renamed"));
    let (library_local, chat_local): (bool, bool) = sqlx::query_as(
        "SELECT l.local_only, c.local_only FROM library_entries l JOIN chats c ON c.chat_id = l.chat_id",
    )
    .fetch_one(harness.pool())
    .await
    .expect("both rows");
    assert!(library_local && chat_local);
    let (status, _) = harness
        .call(
            Method::PATCH,
            "/v1/chats/-77",
            "cli",
            Some("cli"),
            Some(json!({})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "an empty patch is refused");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn per_chat_commands_need_a_resolved_chat_and_carry_its_id_and_the_actor() {
    let harness = Harness::start().await;
    let collector = Collector::start(&harness.state.bus, always_done()).await;
    add(&harness, json!({ "reference": "@uy_bancos" })).await;

    let (status, body) = harness.post("/v1/chats/%40uy_bancos/pause", None).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (StatusCode::CONFLICT, Some("conflict")),
        "not resolved yet"
    );

    let key = chats::ref_key("@uy_bancos");
    chats::resolve_library_entry(harness.pool(), &key, Some(-1_001_234), "found")
        .await
        .expect("resolved");
    for command in ["pause", "resume", "recheck", "refetch", "backfill-deeper"] {
        let (status, _) = harness
            .post(
                &format!("/v1/chats/%40uy_bancos/{command}"),
                Some(json!({ "days": 3 })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{command}");
    }
    let rechecks = collector.requests("recheck");
    assert_eq!(
        (
            rechecks[0].chat_id,
            rechecks[0].days,
            rechecks[0].actor.as_str()
        ),
        (Some(-1_001_234), Some(3), "tg:1")
    );
    assert_eq!(collector.requests("backfill_deeper").len(), 1);
    assert_eq!(collector.requests("pause")[0].chat_id, Some(-1_001_234));
    let (status, _) = harness
        .post("/v1/chats/%40uy_bancos/recheck", Some(json!({ "days": 0 })))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = harness.post("/v1/collector/pause", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        collector
            .requests("pause")
            .last()
            .and_then(|request| request.chat_id),
        None
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn deleting_a_chat_removes_it_from_the_library_and_keeps_the_archive() {
    let harness = Harness::start().await;
    let collector = Collector::start(&harness.state.bus, always_done()).await;
    add(&harness, json!({ "reference": "@uy_bancos" })).await;
    let (status, body) = harness
        .call(
            Method::DELETE,
            "/v1/chats/%40uy_bancos",
            "tg:1",
            Some("bot"),
            Some(json!({ "confirm": true })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        chats::library(harness.pool())
            .await
            .expect("rows")
            .is_empty()
    );
    let toml = std::fs::read_to_string(harness.dir.path().join("config/chats.toml"))
        .expect("the library file");
    assert!(!toml.contains("uy_bancos"));
    assert_eq!(
        collector.requests("reload_library").len(),
        2,
        "after the add and after the delete"
    );
    let (status, _) = harness
        .call(
            Method::DELETE,
            "/v1/chats/%40uy_bancos?confirm=true",
            "tg:1",
            Some("bot"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_listing_merges_the_library_the_database_and_the_collectors_phase() {
    let harness = Harness::start().await;
    add(
        &harness,
        json!({ "reference": "@uy_bancos", "name": "Bancos" }),
    )
    .await;
    let key = chats::ref_key("@uy_bancos");
    chats::resolve_library_entry(harness.pool(), &key, Some(-42), "found")
        .await
        .expect("resolved");
    sqlx::query("UPDATE chats SET title = 'Bancos del Uruguay', message_count = 12, last_at = now() WHERE chat_id = -42")
        .execute(harness.pool())
        .await
        .expect("updated");
    sqlx::query("INSERT INTO chats (chat_id, title) VALUES (-99, 'Orphan')")
        .execute(harness.pool())
        .await
        .expect("an archive-only chat");
    *harness.state.collector.write().await = Some(crate::state::CachedStatus {
        status: serde_json::from_value(json!({
            "at": "2026-12-20T10:00:00Z", "run_state": "running", "library": [], "library_synced": true,
            "chats": [{
                "chat_id": -42, "title": "t", "phase": "live", "last_id": 1, "records": 12,
                "newest_date": null, "oldest_date": null, "paused": true, "error": null,
                "last_contact_at": null, "last_recheck_at": null, "backfill_kind": "",
                "backfill_progress": null, "possible_loss_since": null
            }],
            "disk": null, "flood_waits": [], "warnings": []
        }))
        .expect("a status"),
        seen_at: jiff::Timestamp::now(),
    });
    let (status, list) = harness.get("/v1/chats").await;
    assert_eq!(status, StatusCode::OK);
    let list = list.as_array().expect("an array");
    assert_eq!(list.len(), 2);
    let known = list
        .iter()
        .find(|view| view["chat_id"] == -42)
        .expect("the library chat");
    assert_eq!(known["title"], "Bancos del Uruguay");
    assert_eq!(known["messages"], 12);
    assert_eq!(known["phase"], "live");
    assert_eq!(known["paused"], true);
    assert!(known["lag_s"].as_i64().is_some_and(|lag| lag >= 0));
    let orphan = list
        .iter()
        .find(|view| view["chat_id"] == -99)
        .expect("the archive-only chat");
    assert_eq!(orphan["reference"], "-99");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_collectors_status_resolves_library_entries_by_their_display_reference() {
    let harness = Harness::start().await;
    add(&harness, json!({ "reference": "@uy_bancos" })).await;
    add(
        &harness,
        json!({ "reference": "https://t.me/+HashThatMustNotLeak01" }),
    )
    .await;
    let shown = homedeck_chats::refs::display_ref("https://t.me/+HashThatMustNotLeak01", false);
    let status = serde_json::from_value(json!({
        "at": "2026-12-20T10:00:00Z", "run_state": "running", "chats": [], "disk": null, "flood_waits": [],
        "warnings": [], "library_synced": true,
        "library": [
            { "reference": "@uy_bancos", "status": "found", "chat_id": -500 },
            { "reference": shown, "status": "need_to_join", "chat_id": null }
        ]
    }))
    .expect("a status");
    library_sync::on_status(&harness.state, &status).await;
    let rows = chats::library(harness.pool()).await.expect("rows");
    let public = rows
        .iter()
        .find(|row| row.ref_display == "@uy_bancos")
        .expect("a row");
    assert_eq!(
        (public.chat_id, public.resolution.as_deref()),
        (Some(-500), Some("found"))
    );
    let private = rows
        .iter()
        .find(|row| row.ref_display != "@uy_bancos")
        .expect("a row");
    assert_eq!(
        (private.chat_id, private.resolution.as_deref()),
        (None, Some("need_to_join"))
    );
    eventually(|| async { chats::get(harness.pool(), -500).await.ok().flatten() }).await;
}
