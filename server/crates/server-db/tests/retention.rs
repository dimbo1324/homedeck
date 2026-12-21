mod support;

use server_db::retention;

async fn count(pool: &sqlx::PgPool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn nothing_is_removed_for_zero_days() {
    let db = support::start().await;
    sqlx::query("INSERT INTO model_spending (day, alias) VALUES ('2020-01-01', 'smart')")
        .execute(&db.pool)
        .await
        .unwrap();
    assert_eq!(retention::prune_spending(&db.pool, 0).await.unwrap(), 0);
    assert_eq!(count(&db.pool, "model_spending").await, 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn old_counts_go_and_recent_ones_stay() {
    let db = support::start().await;
    sqlx::query(
        "INSERT INTO model_spending (day, alias) VALUES ('2020-01-01', 'smart'), (CURRENT_DATE, 'smart')",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO model_chain_days (day, alias) VALUES ('2020-01-01', 'smart'), (CURRENT_DATE, 'smart')",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    assert_eq!(retention::prune_spending(&db.pool, 30).await.unwrap(), 2);
    assert_eq!(count(&db.pool, "model_spending").await, 1);
    assert_eq!(count(&db.pool, "model_chain_days").await, 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn old_figures_samples_and_reports_go() {
    let db = support::start().await;
    sqlx::query(
        "INSERT INTO storage_samples (day, subject, bytes) VALUES ('2020-01-01', 'size:archive', 1), (CURRENT_DATE, 'size:archive', 2)",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO system_reports (kind, at, payload) VALUES ('morning', '2020-01-01T00:00:00Z', '{}'), ('morning', now(), '{}')",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    assert_eq!(retention::prune_figures(&db.pool, 30).await.unwrap(), 1);
    assert_eq!(retention::prune_reports(&db.pool, 30).await.unwrap(), 1);
    assert_eq!(count(&db.pool, "storage_samples").await, 1);
    assert_eq!(count(&db.pool, "system_reports").await, 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_old_transcript_loses_its_text_and_says_why_while_a_picture_text_stays() {
    let db = support::start().await;
    sqlx::query(
        "INSERT INTO message_media (chat_id, msg_id, date, type, status, text) VALUES
            (1, 1, '2020-01-01T00:00:00Z', 'voice', 'done', 'old words'),
            (1, 2, now(), 'voice', 'done', 'new words'),
            (1, 3, '2020-01-01T00:00:00Z', 'photo', 'done', 'old ocr')",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO media_blobs (sha256, kind, text, processed_at) VALUES ('a', 'transcript', 'x', '2020-01-01T00:00:00Z'), ('b', 'ocr', 'y', '2020-01-01T00:00:00Z')",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        retention::prune_transcripts(&db.pool, 365).await.unwrap(),
        1
    );
    let rows: Vec<(i64, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT msg_id, text, error FROM message_media ORDER BY msg_id")
            .fetch_all(&db.pool)
            .await
            .unwrap();
    assert_eq!(rows[0].1, None);
    assert!(rows[0].2.as_deref().unwrap().contains("retention"));
    assert_eq!(rows[1].1.as_deref(), Some("new words"));
    assert_eq!(rows[2].1.as_deref(), Some("old ocr"));
    assert_eq!(count(&db.pool, "media_blobs").await, 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_removed_transcript_is_no_longer_searchable_but_the_message_still_is() {
    let db = support::start().await;
    sqlx::query(
        "INSERT INTO messages (chat_id, msg_id, date, text, lang, tsv)
         VALUES (1, 1, '2020-01-01T00:00:00Z', 'plain keyword', 'en', hd_message_tsv('en', 'plain keyword', NULL))",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO message_media (chat_id, msg_id, date, type, status, text, sha256)
         VALUES (1, 1, '2020-01-01T00:00:00Z', 'voice', 'done', 'zanzibar', 'abc')",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query("SELECT hd_rebuild_aux(ARRAY[1]::bigint[], ARRAY[1]::bigint[])")
        .execute(&db.pool)
        .await
        .unwrap();
    let finds = |word: &'static str| {
        let pool = db.pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM messages WHERE tsv @@ hd_query($1)")
                .bind(word)
                .fetch_one(&pool)
                .await
                .unwrap()
        }
    };
    assert_eq!(finds("zanzibar").await, 1);
    assert_eq!(
        retention::prune_transcripts(&db.pool, 365).await.unwrap(),
        1
    );
    assert_eq!(finds("zanzibar").await, 0);
    assert_eq!(finds("keyword").await, 1);
    let aux: Option<String> = sqlx::query_scalar("SELECT aux_text FROM messages WHERE msg_id = 1")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(aux, None);
}
