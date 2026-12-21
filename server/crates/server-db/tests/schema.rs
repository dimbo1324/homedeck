mod support;

use jiff::Timestamp;
use sqlx::PgPool;

async fn scalar_bool(pool: &PgPool, sql: &str) -> bool {
    let (value,): (bool,) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .fetch_one(pool)
        .await
        .unwrap();
    value
}

async fn count(pool: &PgPool, sql: &'static str) -> i64 {
    let (value,): (i64,) = sqlx::query_as(sql).fetch_one(pool).await.unwrap();
    value
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_migrations_apply_on_an_empty_database_and_again_without_harm() {
    let db = support::start().await;
    for table in [
        "chats",
        "library_entries",
        "messages",
        "message_media",
        "media_blobs",
        "links",
        "message_links",
        "embeddings",
        "threads",
        "thread_members",
        "dup_clusters",
        "dup_members",
        "topics",
        "message_topics",
        "chat_daily",
        "hot_items",
        "digests",
        "answer_cache",
        "agent_conversations",
        "agent_turns",
        "answer_ratings",
        "model_spending",
        "model_chain_days",
        "settings",
        "heartbeat",
        "audit_log",
        "failed_jobs",
        "event_dedup",
        "schedules",
        "storage_parts",
    ] {
        let found = scalar_bool(
            &db.pool,
            &format!("SELECT to_regclass('public.{table}') IS NOT NULL"),
        )
        .await;
        assert!(found, "{table}");
    }
    for extension in ["vector", "pg_trgm", "unaccent"] {
        let found = scalar_bool(
            &db.pool,
            &format!("SELECT EXISTS (SELECT 1 FROM pg_extension WHERE extname = '{extension}')"),
        )
        .await;
        assert!(found, "{extension}");
    }
    server_db::migrate(&db.pool).await.unwrap();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn ensuring_a_month_creates_its_partition_and_moves_strays_out_of_the_default() {
    let db = support::start().await;
    sqlx::query("INSERT INTO messages (chat_id, msg_id, date, text) VALUES (1, 1, '2026-03-15T10:00:00Z', 'stray')")
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM messages_default").await,
        1
    );

    let at: Timestamp = "2026-03-20T00:00:00Z".parse().unwrap();
    let name = server_db::partitions::ensure(&db.pool, at).await.unwrap();
    assert_eq!(name, "messages_2026_03");
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM messages_default").await,
        0
    );
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM messages_2026_03").await,
        1
    );
    assert_eq!(count(&db.pool, "SELECT count(*) FROM messages").await, 1);

    let again = server_db::partitions::ensure(&db.pool, at).await.unwrap();
    assert_eq!(again, "messages_2026_03");
    sqlx::query("INSERT INTO messages (chat_id, msg_id, date, text) VALUES (1, 2, '2026-03-31T23:59:59Z', 'in month')")
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM messages_2026_03").await,
        2
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_partition_cache_asks_the_database_once_per_month() {
    let db = support::start().await;
    let cache = server_db::partitions::PartitionCache::default();
    let at: Timestamp = "2026-05-02T00:00:00Z".parse().unwrap();
    cache.ensure(&db.pool, at).await.unwrap();
    sqlx::query("DROP TABLE messages_2026_05")
        .execute(&db.pool)
        .await
        .unwrap();
    cache.ensure(&db.pool, at).await.unwrap();
    assert!(
        !scalar_bool(
            &db.pool,
            "SELECT to_regclass('public.messages_2026_05') IS NOT NULL"
        )
        .await
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn accents_and_yo_are_folded_in_all_three_languages() {
    let db = support::start().await;
    for (sql, expected) in [
        (
            "SELECT hd_message_tsv('es', 'La cédula de identidad vence', '') @@ hd_query('cedula')",
            true,
        ),
        (
            "SELECT hd_message_tsv('es', 'La cedula de identidad vence', '') @@ hd_query('cédula')",
            true,
        ),
        (
            "SELECT hd_message_tsv('ru', 'Мне нужен новый счёт', '') @@ hd_query('счет')",
            true,
        ),
        (
            "SELECT hd_message_tsv('ru', 'Мне нужен новый счет', '') @@ hd_query('счёт')",
            true,
        ),
        (
            "SELECT hd_message_tsv('ru', 'Курс доллара вырос', '') @@ hd_query('доллар')",
            true,
        ),
        (
            "SELECT hd_message_tsv('en', 'He is running fast', '') @@ hd_query('runs')",
            true,
        ),
        (
            "SELECT hd_message_tsv('en', 'the quick brown fox', '') @@ hd_query('\"brown fox\"')",
            true,
        ),
        (
            "SELECT hd_message_tsv('en', 'the quick brown fox', '') @@ hd_query('\"fox brown\"')",
            false,
        ),
        (
            "SELECT hd_message_tsv('es', 'hola mundo', '') @@ hd_query('cedula')",
            false,
        ),
    ] {
        assert_eq!(scalar_bool(&db.pool, sql).await, expected, "{sql}");
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_text_of_media_and_links_is_searchable_through_the_second_weight() {
    let db = support::start().await;
    let found = scalar_bool(
        &db.pool,
        "SELECT hd_message_tsv('es', 'foto', 'comprobante de pago del alquiler') @@ hd_query('alquiler')",
    )
    .await;
    assert!(found);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_language_code_picks_its_configuration_and_unknown_ones_the_simple_one() {
    let db = support::start().await;
    for (code, expected) in [
        ("ru", "hd_russian"),
        ("es", "hd_spanish"),
        ("en", "hd_english"),
        ("other", "hd_simple"),
        ("xx", "hd_simple"),
    ] {
        let (config,): (String,) = sqlx::query_as("SELECT hd_ts_config($1)::text")
            .bind(code)
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(config, expected, "{code}");
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_part_of_a_key_is_told_by_one_function_for_each_kind_of_name() {
    let db = support::start().await;
    for (key, expected) in [
        (None, 0),
        (Some("2026-12_001"), 1),
        (Some("2026-12_001.jsonl"), 1),
        (Some("p2:2026-12_001"), 2),
        (Some("p10:2027-01_012.jsonl"), 10),
        (Some("p99:x"), 99),
    ] {
        let found: i32 = sqlx::query_scalar("SELECT hd_part_number($1)")
            .bind(key)
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(found, expected, "{key:?}");
    }
    for (path, expected) in [
        (None, 0),
        (Some("chat_-1001/media/2026-12/5.ogg"), 1),
        (Some("p2/chat_-1001/media/2026-12/5.ogg"), 2),
        (Some("p/x.ogg"), 1),
        (Some("player_5/media/x.ogg"), 1),
    ] {
        let found: i32 = sqlx::query_scalar("SELECT hd_media_part($1)")
            .bind(path)
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(found, expected, "{path:?}");
    }
}
