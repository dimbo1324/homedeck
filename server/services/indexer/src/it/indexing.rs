use super::harness::{CHAT, Env, delete, edit, message, saved, voice_message};

const NOV: &str = "2026-11-30T15:04:05Z";
const DEC: &str = "2026-12-02T10:00:00Z";

fn first_part() -> Vec<String> {
    vec![
        message(1, NOV, "A plain first message with some words in it"),
        voice_message(2, NOV),
        saved(2, "media/2026-11/2.ogg", NOV),
        message(
            3,
            NOV,
            "Read https://example.org/report?utm_source=feed for details",
        ),
    ]
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn rows_are_committed_before_events_and_progress_follows_the_events() {
    let env = Env::start(false).await;
    env.write_file("media/2026-11/2.ogg", b"voice bytes");
    env.write_chat(&[("2026-11_001", first_part())]);

    env.pass().await;
    assert_eq!(env.scalar::<i64>("SELECT count(*) FROM messages").await, 3);
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM archive_progress")
            .await,
        0,
        "the events could not go out, so the mark did not advance"
    );
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM archive_state")
            .await,
        0
    );

    env.bus.ensure_streams().await.unwrap();
    env.pass().await;
    let bytes = std::fs::metadata(env.folder().join("2026-11_001.jsonl"))
        .unwrap()
        .len() as i64;
    assert_eq!(
        env.scalar::<i64>("SELECT bytes_indexed FROM archive_progress")
            .await,
        bytes
    );
    assert_eq!(
        env.scalar::<i64>("SELECT records_indexed FROM archive_progress")
            .await,
        4
    );
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM archive_state")
            .await,
        1
    );

    let messages: Vec<String> = env
        .stream("MSG")
        .await
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    assert_eq!(
        messages
            .iter()
            .filter(|s| *s == &format!("msg.ingested.{CHAT}"))
            .count(),
        3
    );
    let media: Vec<String> = env
        .stream("MEDIA")
        .await
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    assert_eq!(media, ["media.voice"]);
    let links = env.stream("LINK").await;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].0, "link.found");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_new_part_fills_the_tables_the_other_services_read() {
    let env = Env::start(true).await;
    env.write_file("media/2026-11/2.ogg", b"voice bytes");
    env.write_chat(&[("2026-11_001", first_part())]);
    env.pass().await;

    assert_eq!(
        env.scalar::<String>("SELECT title FROM chats WHERE chat_id = -1001")
            .await,
        "Example group"
    );
    assert_eq!(
        env.scalar::<i64>("SELECT message_count FROM chats WHERE chat_id = -1001")
            .await,
        3
    );
    assert_eq!(
        env.scalar::<String>("SELECT archive_part FROM messages WHERE msg_id = 1")
            .await,
        "2026-11_001"
    );
    assert_eq!(
        env.scalar::<String>("SELECT lang FROM messages WHERE msg_id = 1")
            .await,
        "en"
    );
    assert!(
        env.scalar::<bool>(
            "SELECT tsv @@ plainto_tsquery('hd_english', 'words') FROM messages WHERE msg_id = 1"
        )
        .await
    );
    assert_eq!(
        env.scalar::<String>("SELECT type FROM message_media WHERE msg_id = 2")
            .await,
        "voice"
    );
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media WHERE msg_id = 2")
            .await,
        "pending"
    );
    assert_eq!(
        env.scalar::<String>("SELECT file_path FROM message_media WHERE msg_id = 2")
            .await,
        "example_-1001/media/2026-11/2.ogg"
    );
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM message_links WHERE msg_id = 3")
            .await,
        1
    );
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM pg_class WHERE relname = 'messages_2026_11'")
            .await,
        1
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_replay_after_a_crash_publishes_the_same_ids_and_the_server_drops_them() {
    let env = Env::start(true).await;
    env.write_file("media/2026-11/2.ogg", b"voice bytes");
    env.write_chat(&[("2026-11_001", first_part())]);
    env.pass().await;
    let before = env.stream("MSG").await;

    crate::store::progress::reset_scope(&env.pool, Some(CHAT), None)
        .await
        .unwrap();
    env.pass().await;
    let after = env.stream("MSG").await;
    assert_eq!(
        before, after,
        "the same ids inside the duplicate window add nothing"
    );
    assert_eq!(env.scalar::<i64>("SELECT count(*) FROM messages").await, 3);
    let ids: std::collections::HashSet<&String> = before.iter().map(|(_, id)| id).collect();
    assert_eq!(ids.len(), before.len());
    assert!(before.iter().any(|(_, id)| id == "msg.ingested:-1001:1:0"));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_part_that_only_grew_reads_only_the_new_lines() {
    let env = Env::start(true).await;
    env.write_chat(&[("2026-11_001", vec![message(1, NOV, "first message here")])]);
    env.pass().await;
    let events = env.stream("MSG").await.len();
    env.write_chat(&[(
        "2026-11_001",
        vec![
            message(1, NOV, "first message here"),
            message(2, NOV, "second message here"),
        ],
    )]);
    env.pass().await;
    assert_eq!(env.stream("MSG").await.len(), events + 1);
    assert_eq!(
        env.scalar::<i64>("SELECT records_indexed FROM archive_progress")
            .await,
        2
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_rewritten_part_is_read_whole_and_rows_it_no_longer_holds_are_dropped() {
    let env = Env::start(true).await;
    let long = |id: i64| message(id, NOV, &format!("message number {id} with enough text"));
    env.write_chat(&[("2026-11_001", vec![long(1), long(2), long(3)])]);
    env.pass().await;
    assert_eq!(env.scalar::<i64>("SELECT count(*) FROM messages").await, 3);

    env.write_chat(&[("2026-11_001", vec![long(1), long(3)])]);
    env.pass().await;
    let remaining: Vec<i64> = sqlx::query_scalar("SELECT msg_id FROM messages ORDER BY msg_id")
        .fetch_all(&env.pool)
        .await
        .unwrap();
    assert_eq!(remaining, [1, 3]);
    assert_eq!(
        env.scalar::<i64>("SELECT records_indexed FROM archive_progress")
            .await,
        2
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_rewritten_part_left_empty_still_refreshes_the_chat_counters() {
    let env = Env::start(true).await;
    let long = |id: i64| message(id, NOV, &format!("message number {id} with enough text"));
    env.write_chat(&[("2026-11_001", vec![long(1), long(2)])]);
    env.pass().await;
    assert_eq!(
        env.scalar::<i64>("SELECT message_count FROM chats WHERE chat_id = -1001")
            .await,
        2
    );

    env.write_chat(&[("2026-11_001", vec![])]);
    env.pass().await;
    assert_eq!(env.scalar::<i64>("SELECT count(*) FROM messages").await, 0);
    assert_eq!(
        env.scalar::<i64>("SELECT message_count FROM chats WHERE chat_id = -1001")
            .await,
        0
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_part_that_vanished_takes_its_rows_with_it() {
    let env = Env::start(true).await;
    let october = message(
        1,
        "2026-10-05T10:00:00Z",
        "an october message with https://example.org/old",
    );
    env.write_chat(&[
        ("2026-10_001", vec![october]),
        (
            "2026-11_001",
            vec![message(2, NOV, "a november message with words")],
        ),
    ]);
    env.pass().await;
    assert_eq!(env.scalar::<i64>("SELECT count(*) FROM messages").await, 2);
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM message_links")
            .await,
        1
    );

    env.write_chat(&[(
        "2026-11_001",
        vec![message(2, NOV, "a november message with words")],
    )]);
    env.pass().await;
    let left: Vec<i64> = sqlx::query_scalar("SELECT msg_id FROM messages")
        .fetch_all(&env.pool)
        .await
        .unwrap();
    assert_eq!(left, [2]);
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM message_links")
            .await,
        0
    );
    let parts: Vec<String> = sqlx::query_scalar("SELECT part FROM archive_progress")
        .fetch_all(&env.pool)
        .await
        .unwrap();
    assert_eq!(parts, ["2026-11_001.jsonl"]);
    assert_eq!(
        env.scalar::<i64>("SELECT message_count FROM chats WHERE chat_id = -1001")
            .await,
        1
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_edit_is_applied_and_a_later_re_read_of_the_message_does_not_undo_it() {
    let env = Env::start(true).await;
    env.write_chat(&[
        (
            "2026-11_001",
            vec![message(1, NOV, "the original text of the message")],
        ),
        (
            "2026-12_001",
            vec![edit(1, DEC, "the edited text of the message")],
        ),
    ]);
    env.pass().await;
    assert_eq!(
        env.scalar::<String>("SELECT text FROM messages WHERE msg_id = 1")
            .await,
        "the edited text of the message"
    );
    assert!(
        env.scalar::<bool>("SELECT edit_date IS NOT NULL FROM messages WHERE msg_id = 1")
            .await
    );
    let edited = env
        .stream("MSG")
        .await
        .iter()
        .filter(|(s, _)| s.starts_with("msg.edited."))
        .count();
    assert_eq!(edited, 1);

    env.write_chat(&[
        (
            "2026-11_001",
            vec![
                message(0, NOV, "an older message merged in by a backfill"),
                message(1, NOV, "the original text of the message"),
            ],
        ),
        (
            "2026-12_001",
            vec![edit(1, DEC, "the edited text of the message")],
        ),
    ]);
    env.pass().await;
    assert_eq!(
        env.scalar::<String>("SELECT text FROM messages WHERE msg_id = 1")
            .await,
        "the edited text of the message"
    );
    assert!(
        env.scalar::<bool>(
            "SELECT tsv @@ plainto_tsquery('hd_english', 'edited') FROM messages WHERE msg_id = 1"
        )
        .await
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_deletion_marks_the_message_and_is_not_undone_by_a_re_read() {
    let env = Env::start(true).await;
    env.write_chat(&[
        (
            "2026-11_001",
            vec![
                message(1, NOV, "this one will be deleted"),
                message(2, NOV, "this one stays"),
            ],
        ),
        ("2026-12_001", vec![delete(&[1, 99], DEC)]),
    ]);
    env.pass().await;
    assert!(
        env.scalar::<bool>("SELECT deleted_at IS NOT NULL FROM messages WHERE msg_id = 1")
            .await
    );
    assert!(
        env.scalar::<bool>("SELECT deleted_at IS NULL FROM messages WHERE msg_id = 2")
            .await
    );
    assert_eq!(
        env.scalar::<i64>("SELECT message_count FROM chats WHERE chat_id = -1001")
            .await,
        1
    );
    let deleted: Vec<_> = env
        .stream("MSG")
        .await
        .into_iter()
        .filter(|(s, _)| s.starts_with("msg.deleted."))
        .collect();
    assert_eq!(
        deleted.len(),
        1,
        "the unknown id 99 produced no event of its own"
    );

    crate::store::progress::reset_scope(&env.pool, Some(CHAT), None)
        .await
        .unwrap();
    env.pass().await;
    assert!(
        env.scalar::<bool>("SELECT deleted_at IS NOT NULL FROM messages WHERE msg_id = 1")
            .await
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_saved_file_found_again_unchanged_keeps_its_finished_result() {
    let env = Env::start(true).await;
    env.write_file("media/2026-11/2.ogg", b"voice bytes");
    env.write_chat(&[(
        "2026-11_001",
        vec![voice_message(2, NOV), saved(2, "media/2026-11/2.ogg", NOV)],
    )]);
    env.pass().await;
    sqlx::query("UPDATE message_media SET status = 'done', text = 'transcript' WHERE msg_id = 2")
        .execute(&env.pool)
        .await
        .unwrap();
    crate::store::progress::reset_scope(&env.pool, Some(CHAT), None)
        .await
        .unwrap();
    env.pass().await;
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media WHERE msg_id = 2")
            .await,
        "done"
    );
    assert_eq!(
        env.scalar::<String>("SELECT text FROM message_media WHERE msg_id = 2")
            .await,
        "transcript"
    );
    assert_eq!(
        env.stream("MEDIA").await.len(),
        1,
        "no second job for a finished file"
    );

    env.write_file("media/2026-11/2.ogg", b"a different recording");
    crate::store::progress::reset_scope(&env.pool, Some(CHAT), None)
        .await
        .unwrap();
    env.pass().await;
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media WHERE msg_id = 2")
            .await,
        "pending"
    );
    assert!(
        env.scalar::<bool>("SELECT text IS NULL FROM message_media WHERE msg_id = 2")
            .await
    );
    assert_eq!(
        env.stream("MEDIA").await.len(),
        2,
        "a changed file is a new job"
    );
}
