mod support;

use jiff::Timestamp;
use server_common::privacy::LocalOnlyLookup;
use server_db::chats::{self, NewLibraryEntry, PgLocalOnly};
use server_db::{audit, dedup, failed_jobs, heartbeat, settings};
use sqlx::PgPool;

async fn add_chat(pool: &PgPool, chat_id: i64, local_only: bool) {
    sqlx::query("INSERT INTO chats (chat_id, local_only) VALUES ($1, $2)")
        .bind(chat_id)
        .bind(local_only)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_unknown_chat_counts_as_local_only() {
    let db = support::start().await;
    add_chat(&db.pool, 1, false).await;
    add_chat(&db.pool, 2, true).await;
    let lookup = PgLocalOnly(db.pool.clone());
    assert!(!lookup.any_local_only(&[1]).await.unwrap());
    assert!(lookup.any_local_only(&[2]).await.unwrap());
    assert!(lookup.any_local_only(&[1, 2]).await.unwrap());
    assert!(
        lookup.any_local_only(&[1, 99]).await.unwrap(),
        "99 is unknown, so it is treated as private"
    );
    assert!(!lookup.any_local_only(&[1, 1]).await.unwrap());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_archive_has_a_local_only_chat_only_while_one_exists() {
    let db = support::start().await;
    let lookup = PgLocalOnly(db.pool.clone());
    assert!(!lookup.any_local_only_anywhere().await.unwrap());
    add_chat(&db.pool, 1, false).await;
    assert!(!lookup.any_local_only_anywhere().await.unwrap());
    add_chat(&db.pool, 2, true).await;
    assert!(lookup.any_local_only_anywhere().await.unwrap());
    sqlx::query("DELETE FROM chats WHERE chat_id = 2")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(!lookup.any_local_only_anywhere().await.unwrap());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_owners_settings_reach_the_chat_and_survive_an_archive_update() {
    let db = support::start().await;
    let tags = vec!["banks".to_string()];
    let key = chats::insert_library_entry(
        &db.pool,
        &NewLibraryEntry {
            reference: "@Uy_Bancos",
            name: Some("Bancos"),
            local_only: true,
            tags: &tags,
            lang_hint: Some("es"),
            added_by: "cli",
        },
    )
    .await
    .unwrap();
    chats::resolve_library_entry(&db.pool, &key, Some(-1001), "ok")
        .await
        .unwrap();
    chats::upsert_from_archive(
        &db.pool,
        &chats::ArchiveChat {
            chat_id: -1001,
            title: Some("Bancos UY".to_string()),
            username: Some("uy_bancos".to_string()),
            kind: Some("supergroup".to_string()),
            folder: "bancos_1001".to_string(),
        },
    )
    .await
    .unwrap();
    let chat = chats::get(&db.pool, -1001).await.unwrap().unwrap();
    assert!(chat.local_only);
    assert_eq!(chat.tags, tags);
    assert_eq!(chat.lang_hint.as_deref(), Some("es"));
    assert_eq!(chat.title.as_deref(), Some("Bancos UY"));
    assert_eq!(
        chats::ids_with_tags(&db.pool, &tags).await.unwrap(),
        [-1001]
    );
    assert!(
        chats::ids_with_tags(&db.pool, &["nothing".to_string()])
            .await
            .unwrap()
            .is_empty()
    );

    chats::update_settings(
        &db.pool,
        &key,
        Some(-1001),
        Some(false),
        None,
        None,
        Some(false),
    )
    .await
    .unwrap();
    let chat = chats::get(&db.pool, -1001).await.unwrap().unwrap();
    assert!(!chat.local_only && !chat.enabled);
    assert!(!chats::library(&db.pool).await.unwrap()[0].local_only);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_invitation_hash_never_reaches_the_database() {
    let db = support::start().await;
    chats::insert_library_entry(
        &db.pool,
        &NewLibraryEntry {
            reference: "https://t.me/+SecretHash99",
            name: None,
            local_only: true,
            tags: &[],
            lang_hint: None,
            added_by: "cli",
        },
    )
    .await
    .unwrap();
    let (leaks,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM library_entries WHERE library_entries::text LIKE '%SecretHash99%'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(leaks, 0);
    assert_eq!(
        chats::library(&db.pool).await.unwrap()[0].ref_display,
        "https://t.me/+…"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_event_is_first_only_once_per_consumer_until_forgotten() {
    let db = support::start().await;
    assert!(dedup::first_time(&db.pool, "indexer", "e1").await.unwrap());
    assert!(!dedup::first_time(&db.pool, "indexer", "e1").await.unwrap());
    assert!(
        dedup::first_time(&db.pool, "analytics", "e1")
            .await
            .unwrap()
    );
    dedup::forget(&db.pool, "indexer", "e1").await.unwrap();
    assert!(dedup::first_time(&db.pool, "indexer", "e1").await.unwrap());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn pruning_drops_only_marks_older_than_ninety_days() {
    let db = support::start().await;
    dedup::first_time(&db.pool, "c", "new").await.unwrap();
    sqlx::query("INSERT INTO event_dedup (consumer, event_id, at) VALUES ('c', 'old', now() - interval '100 days')")
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(dedup::prune(&db.pool).await.unwrap(), 1);
    assert!(!dedup::first_time(&db.pool, "c", "new").await.unwrap());
    assert!(dedup::first_time(&db.pool, "c", "old").await.unwrap());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_heartbeat_never_goes_backwards_and_the_latest_is_the_newest() {
    let db = support::start().await;
    assert_eq!(heartbeat::latest(&db.pool).await.unwrap(), None);
    let early: Timestamp = "2026-12-20T10:00:00Z".parse().unwrap();
    let late: Timestamp = "2026-12-20T10:05:00Z".parse().unwrap();
    heartbeat::record(&db.pool, "agent", late, "1")
        .await
        .unwrap();
    heartbeat::record(&db.pool, "agent", early, "2")
        .await
        .unwrap();
    heartbeat::record(&db.pool, "indexer", early, "1")
        .await
        .unwrap();
    let all = heartbeat::all(&db.pool).await.unwrap();
    assert_eq!(all.len(), 2);
    let agent = all.iter().find(|beat| beat.service == "agent").unwrap();
    assert_eq!(agent.at, late);
    assert_eq!(agent.version.as_deref(), Some("2"));
    assert_eq!(heartbeat::latest(&db.pool).await.unwrap(), Some(late));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_failed_job_is_stored_with_its_payload_and_a_bounded_error() {
    let db = support::start().await;
    failed_jobs::insert(&db.pool, "JOBS", "job.reindex", br#"{"a":1}"#, "boom", 5)
        .await
        .unwrap();
    failed_jobs::insert(
        &db.pool,
        "JOBS",
        "job.reindex",
        b"not json",
        &"e".repeat(3000),
        1,
    )
    .await
    .unwrap();
    assert_eq!(failed_jobs::count_since(&db.pool, 24).await.unwrap(), 2);
    let (payload,): (Option<serde_json::Value>,) =
        sqlx::query_as("SELECT payload FROM failed_jobs WHERE error = 'boom'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(payload.unwrap()["a"], 1);
    let (unparsed, length): (bool, i32) =
        sqlx::query_as("SELECT payload IS NULL, length(error) FROM failed_jobs WHERE attempts = 1")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(unparsed);
    assert_eq!(length, 2000);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn settings_are_typed_values_that_can_be_replaced_and_deleted() {
    let db = support::start().await;
    assert_eq!(
        settings::get::<String>(&db.pool, "digest.mode")
            .await
            .unwrap(),
        None
    );
    settings::set(&db.pool, "digest.mode", &"auto")
        .await
        .unwrap();
    assert_eq!(
        settings::get::<String>(&db.pool, "digest.mode")
            .await
            .unwrap()
            .as_deref(),
        Some("auto")
    );
    settings::set(&db.pool, "digest.mode", &"manual")
        .await
        .unwrap();
    assert_eq!(
        settings::get::<String>(&db.pool, "digest.mode")
            .await
            .unwrap()
            .as_deref(),
        Some("manual")
    );
    settings::set(&db.pool, settings::keys::DIGEST_AUTO_HOURS, &6u32)
        .await
        .unwrap();
    assert_eq!(
        settings::get::<u32>(&db.pool, settings::keys::DIGEST_AUTO_HOURS)
            .await
            .unwrap(),
        Some(6)
    );
    assert_eq!(
        settings::get::<String>(&db.pool, settings::keys::DIGEST_AUTO_HOURS)
            .await
            .unwrap(),
        None
    );
    settings::delete(&db.pool, "digest.mode").await.unwrap();
    assert_eq!(
        settings::get::<String>(&db.pool, "digest.mode")
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_audit_log_stores_redacted_parameters() {
    let db = support::start().await;
    audit::record(
        &db.pool,
        "tg:1",
        "bot",
        "login",
        serde_json::json!({ "phone": "+598", "n": 1 }),
        "ok",
    )
    .await
    .unwrap();
    let (params,): (serde_json::Value,) = sqlx::query_as("SELECT params FROM audit_log")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(params["phone"], "<redacted>");
    assert_eq!(params["n"], 1);
}
