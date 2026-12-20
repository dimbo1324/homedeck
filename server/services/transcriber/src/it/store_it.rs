use super::harness::Env;
use crate::store;

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_finished_transcript_lands_in_the_message_and_the_blob_table_together() {
    let env = Env::start("exit 0").await;
    let job = env.recording(1, b"abc");
    store::finish(&env.pool, &job, "hello", Some("en"), "whisper", true)
        .await
        .unwrap();
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media")
            .await,
        "done"
    );
    assert_eq!(
        env.scalar::<String>("SELECT text FROM message_media").await,
        "hello"
    );
    assert_eq!(
        env.scalar::<String>("SELECT model FROM message_media")
            .await,
        "whisper"
    );
    assert!(
        env.scalar::<bool>("SELECT processed_at IS NOT NULL AND error IS NULL FROM message_media")
            .await
    );
    let blob = store::blob(&env.pool, &job.sha256).await.unwrap().unwrap();
    assert_eq!(
        (
            blob.text.as_str(),
            blob.lang.as_deref(),
            blob.model.as_str()
        ),
        ("hello", Some("en"), "whisper")
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn reusing_a_blob_does_not_rewrite_it_and_a_missing_blob_is_none() {
    let env = Env::start("exit 0").await;
    let job = env.recording(1, b"abc");
    assert!(store::blob(&env.pool, &job.sha256).await.unwrap().is_none());
    store::finish(&env.pool, &job, "first", None, "m", true)
        .await
        .unwrap();
    let again = env.recording(2, b"abc");
    let again = server_common::events::MediaJob {
        sha256: job.sha256.clone(),
        ..again
    };
    store::finish(&env.pool, &again, "first", None, "m", false)
        .await
        .unwrap();
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM media_blobs").await,
        1
    );
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM message_media WHERE status = 'done'")
            .await,
        2
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_failure_keeps_an_earlier_text_counts_the_attempt_and_clips_the_error() {
    let env = Env::start("exit 0").await;
    let job = env.recording(1, b"abc");
    store::finish(&env.pool, &job, "kept", None, "m", true)
        .await
        .unwrap();
    store::mark_failed(&env.pool, &job, &"e".repeat(2000))
        .await
        .unwrap();
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media")
            .await,
        "failed"
    );
    assert_eq!(
        env.scalar::<String>("SELECT text FROM message_media").await,
        "kept"
    );
    assert_eq!(
        env.scalar::<i32>("SELECT attempts FROM message_media")
            .await,
        1
    );
    assert_eq!(
        env.scalar::<i32>("SELECT length(error) FROM message_media")
            .await,
        500
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_night_queue_is_the_deferred_rows_oldest_message_first() {
    let env = Env::start("exit 0").await;
    let (late, early) = (env.recording(19, b"late"), env.recording(2, b"early"));
    store::mark_deferred(&env.pool, &late, Some(1500.0))
        .await
        .unwrap();
    store::mark_deferred(&env.pool, &early, Some(1800.0))
        .await
        .unwrap();
    assert_eq!(
        env.scalar::<f64>("SELECT duration FROM message_media WHERE msg_id = 2")
            .await,
        1800.0
    );
    let next = store::next_deferred(&env.pool).await.unwrap().unwrap();
    assert_eq!(next.msg_id, 2);
    assert_eq!(next.media_type, server_common::events::MediaType::Voice);
    store::finish(&env.pool, &early, "t", None, "m", true)
        .await
        .unwrap();
    assert_eq!(
        store::next_deferred(&env.pool)
            .await
            .unwrap()
            .unwrap()
            .msg_id,
        19
    );
    store::mark_failed(&env.pool, &late, "x").await.unwrap();
    assert!(store::next_deferred(&env.pool).await.unwrap().is_none());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_chats_language_hint_is_read_when_the_job_has_none() {
    let env = Env::start("exit 0").await;
    assert_eq!(store::lang_hint(&env.pool, -1001).await.unwrap(), None);
    sqlx::query("INSERT INTO chats (chat_id, lang_hint) VALUES (-1001, 'es')")
        .execute(&env.pool)
        .await
        .unwrap();
    assert_eq!(
        store::lang_hint(&env.pool, -1001).await.unwrap().as_deref(),
        Some("es")
    );
}
