use axum::http::{Method, StatusCode};
use jiff::Timestamp;
use serde_json::{Value, json};
use server_common::selfcheck::CHAT_ID;

use super::harness::Harness;

const OTHER: i64 = -1001;

async fn count(harness: &Harness, sql: &str, chat_id: i64) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
        .bind(chat_id)
        .fetch_one(harness.pool())
        .await
        .expect("a number")
}

async fn seed(harness: &Harness) {
    let at: Timestamp = "2001-02-10T12:00:00Z".parse().expect("an instant");
    server_db::partitions::ensure(harness.pool(), at)
        .await
        .expect("a partition");
    for chat_id in [CHAT_ID, OTHER] {
        sqlx::query("INSERT INTO chats (chat_id, title, message_count) VALUES ($1, 'invented', 3)")
            .bind(chat_id)
            .execute(harness.pool())
            .await
            .expect("a chat");
        sqlx::query(
            "INSERT INTO messages (chat_id, msg_id, date, text, archive_part)
             SELECT $1, g, '2001-02-10T12:00:00Z'::timestamptz + (g || ' seconds')::interval,
                    'invented text', '2001-02_001'
             FROM generate_series(1, 3) g",
        )
        .bind(chat_id)
        .execute(harness.pool())
        .await
        .expect("messages");
        sqlx::query(
            "INSERT INTO archive_progress (chat_id, part, bytes_indexed, records_indexed)
             VALUES ($1, '2001-02_001.jsonl', 100, 3)",
        )
        .bind(chat_id)
        .execute(harness.pool())
        .await
        .expect("progress");
        sqlx::query(
            "INSERT INTO archive_state (chat_id, folder, state_hash) VALUES ($1, 'f', 'h')",
        )
        .bind(chat_id)
        .execute(harness.pool())
        .await
        .expect("state");
        sqlx::query("INSERT INTO agent_conversations (id, actor, scope) VALUES ($1, 'cli', $2)")
            .bind(format!("conversation-{chat_id}"))
            .bind(json!({ "chats": [chat_id] }))
            .execute(harness.pool())
            .await
            .expect("a conversation");
    }
}

async fn purge(harness: &Harness, actor: &str, channel: &str, body: Value) -> (StatusCode, Value) {
    harness
        .call(
            Method::POST,
            "/v1/selfcheck/purge",
            actor,
            Some(channel),
            Some(body),
        )
        .await
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_purge_removes_the_reserved_chat_and_touches_no_other() {
    let harness = Harness::start().await;
    seed(&harness).await;
    let (status, body) = purge(&harness, "cli", "cli", json!({ "confirm": true })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let tables: Vec<&str> = body["removed"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|row| row["table"].as_str().expect("a name"))
        .collect();
    for table in [
        "messages",
        "archive_progress",
        "archive_state",
        "chats",
        "agent_conversations",
    ] {
        assert!(tables.contains(&table), "{table}: {tables:?}");
    }
    assert!(body["total"].as_u64().expect("a total") >= 3 + 1 + 1 + 1 + 1);
    for sql in [
        "SELECT count(*) FROM messages WHERE chat_id = $1",
        "SELECT count(*) FROM archive_progress WHERE chat_id = $1",
        "SELECT count(*) FROM archive_state WHERE chat_id = $1",
        "SELECT count(*) FROM chats WHERE chat_id = $1",
    ] {
        assert_eq!(count(&harness, sql, CHAT_ID).await, 0, "{sql}");
    }
    assert_eq!(
        count(
            &harness,
            "SELECT count(*) FROM messages WHERE chat_id = $1",
            OTHER
        )
        .await,
        3
    );
    assert_eq!(
        count(
            &harness,
            "SELECT count(*) FROM chats WHERE chat_id = $1",
            OTHER
        )
        .await,
        1
    );
    let conversations: i64 = sqlx::query_scalar("SELECT count(*) FROM agent_conversations")
        .fetch_one(harness.pool())
        .await
        .expect("a count");
    assert_eq!(
        conversations, 1,
        "only the other chat's conversation is left"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_second_purge_finds_nothing() {
    let harness = Harness::start().await;
    seed(&harness).await;
    purge(&harness, "cli", "cli", json!({ "confirm": true })).await;
    let (status, body) = purge(&harness, "cli", "cli", json!({ "confirm": true })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["total"], 0);
    assert_eq!(body["removed"], json!([]));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn without_confirm_nothing_is_removed() {
    let harness = Harness::start().await;
    seed(&harness).await;
    let (status, body) = purge(&harness, "cli", "cli", json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "confirmation_required");
    assert_eq!(
        count(
            &harness,
            "SELECT count(*) FROM messages WHERE chat_id = $1",
            CHAT_ID
        )
        .await,
        3
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn only_the_owners_doors_may_purge() {
    let harness = Harness::start().await;
    seed(&harness).await;
    for (actor, channel) in [("mcp", "mcp"), ("tg:1", "api"), ("system", "scheduler")] {
        let (status, body) = purge(&harness, actor, channel, json!({ "confirm": true })).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{actor} {channel}: {body}");
    }
    assert_eq!(
        count(
            &harness,
            "SELECT count(*) FROM messages WHERE chat_id = $1",
            CHAT_ID
        )
        .await,
        3
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_purge_is_audited_before_and_after() {
    let harness = Harness::start().await;
    seed(&harness).await;
    purge(&harness, "cli", "cli", json!({ "confirm": true })).await;
    let rows = harness.audit_rows().await;
    let actions: Vec<&str> = rows
        .iter()
        .filter(|row| row.2.starts_with("selfcheck.purge"))
        .map(|row| row.2.as_str())
        .collect();
    assert_eq!(
        actions,
        ["selfcheck.purge.started", "selfcheck.purge.finished"]
    );
    let finished = rows
        .iter()
        .find(|row| row.2 == "selfcheck.purge.finished")
        .expect("a finished record");
    assert_eq!(finished.0, "cli");
    assert_eq!(finished.4, "ok");
}
