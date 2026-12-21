//! Storage in parts (docs/storage-parts.md) through the real engine: the keys of a later part,
//! the order of reading, and the rule that a part that is not online never empties the search.

use server_common::events::ReindexJob;
use server_common::storage::ArchiveState;
use tokio_util::sync::CancellationToken;

use super::harness::{Env, message, saved, voice_message};
use crate::jobs::JobsHandler;
use crate::reconcile;

const OCT: &str = "2026-10-05T10:00:00Z";
const NOV: &str = "2026-11-30T15:04:05Z";
const DEC: &str = "2026-12-18T09:00:00Z";
const OCT_KEY: &str = "2026-10_001";
const NOV_KEY: &str = "2026-11_001";
const DEC_KEY: &str = "2026-12_001";
const BOTH: [(u32, bool); 2] = [(1, true), (2, true)];

async fn part_one_alone(env: &Env) {
    env.write_chat(&[
        (OCT_KEY, vec![message(1, OCT, "october text number one")]),
        (NOV_KEY, vec![message(2, NOV, "november text number two")]),
    ]);
    env.pass().await;
}

fn write_part_two(env: &Env) {
    env.write_chat_in(
        2,
        &[
            (
                NOV_KEY,
                vec![message(2, NOV, "november text number two, as copied")],
            ),
            (DEC_KEY, vec![message(3, DEC, "december text number three")]),
        ],
    );
}

async fn switched(env: &Env) {
    part_one_alone(env).await;
    env.open_part(2, ArchiveState::Live);
    env.write_registry(&BOTH, 2);
    write_part_two(env);
    env.pass().await;
}

async fn count(env: &Env, sql: &'static str) -> i64 {
    env.scalar::<i64>(sql).await
}

async fn archive_part(env: &Env, msg_id: i64) -> String {
    sqlx::query_scalar("SELECT archive_part FROM messages WHERE msg_id = $1")
        .bind(msg_id)
        .fetch_one(&env.pool)
        .await
        .unwrap()
}

fn job() -> ReindexJob {
    ReindexJob {
        chat_id: None,
        from: None,
        requested_by: "test".into(),
    }
}

async fn pass_quietly(env: &Env) {
    env.engine
        .pass(false, &CancellationToken::new())
        .await
        .unwrap();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_later_part_is_read_with_its_own_keys_and_the_first_stays_in_the_index() {
    let env = Env::start(true).await;
    switched(&env).await;

    assert_eq!(count(&env, "SELECT count(*) FROM messages").await, 3);
    assert_eq!(
        archive_part(&env, 1).await,
        OCT_KEY,
        "a month only the first part holds"
    );
    assert_eq!(
        archive_part(&env, 2).await,
        format!("p2:{NOV_KEY}"),
        "the newer copy wins"
    );
    assert_eq!(archive_part(&env, 3).await, format!("p2:{DEC_KEY}"));
    let names: Vec<String> =
        sqlx::query_scalar("SELECT part FROM archive_progress ORDER BY part COLLATE \"C\"")
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(
        names,
        [
            "2026-10_001.jsonl",
            "2026-11_001.jsonl",
            "p2:2026-11_001.jsonl",
            "p2:2026-12_001.jsonl"
        ]
    );
    assert_eq!(
        env.scalar::<String>("SELECT text FROM messages WHERE msg_id = 2")
            .await,
        "november text number two, as copied"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_switch_that_leaves_the_chunks_as_they_were_is_still_looked_at() {
    let env = Env::start(true).await;
    env.write_chat(&[(NOV_KEY, vec![message(2, NOV, "november text number two")])]);
    env.pass().await;
    env.open_part(2, ArchiveState::Live);
    env.write_registry(&BOTH, 2);
    env.write_chat_in(
        2,
        &[(NOV_KEY, vec![message(2, NOV, "november text number two")])],
    );
    pass_quietly(&env).await;
    assert_eq!(
        env.scalar::<String>("SELECT archive_part FROM messages WHERE msg_id = 2")
            .await,
        format!("p2:{NOV_KEY}")
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_sealed_part_is_read_until_it_is_complete_and_then_only_by_a_reindex() {
    let env = Env::start(true).await;
    env.write_chat(&[
        (OCT_KEY, vec![message(1, OCT, "october text number one")]),
        (NOV_KEY, vec![message(2, NOV, "november text number two")]),
    ]);
    env.open_part(2, ArchiveState::Live);
    env.write_registry(&BOTH, 2);
    write_part_two(&env);
    env.pass().await;
    assert_eq!(count(&env, "SELECT count(*) FROM messages").await, 3);

    sqlx::query("DELETE FROM messages WHERE msg_id = 1")
        .execute(&env.pool)
        .await
        .unwrap();
    pass_quietly(&env).await;
    assert_eq!(
        count(&env, "SELECT count(*) FROM messages WHERE msg_id = 1").await,
        0,
        "a complete sealed part is not read again"
    );

    JobsHandler::new(env.engine.clone())
        .reindex(job())
        .await
        .unwrap();
    pass_quietly(&env).await;
    assert_eq!(
        count(&env, "SELECT count(*) FROM messages WHERE msg_id = 1").await,
        1
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_reindex_ends_with_the_newest_version_of_a_message() {
    let env = Env::start(true).await;
    switched(&env).await;
    JobsHandler::new(env.engine.clone())
        .reindex(job())
        .await
        .unwrap();
    pass_quietly(&env).await;
    assert_eq!(
        env.scalar::<String>("SELECT text FROM messages WHERE msg_id = 2")
            .await,
        "november text number two, as copied"
    );
    assert_eq!(
        env.scalar::<String>("SELECT archive_part FROM messages WHERE msg_id = 2")
            .await,
        format!("p2:{NOV_KEY}")
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_reindex_from_a_month_ignores_the_number_in_front_of_a_part() {
    let env = Env::start(true).await;
    switched(&env).await;
    let mut from = job();
    from.from = Some("2026-12-01T00:00:00Z".parse().unwrap());
    JobsHandler::new(env.engine.clone())
        .reindex(from)
        .await
        .unwrap();
    let reset: Vec<String> = sqlx::query_scalar(
        "SELECT part FROM archive_progress WHERE head_crc IS NULL ORDER BY part COLLATE \"C\"",
    )
    .fetch_all(&env.pool)
    .await
    .unwrap();
    assert_eq!(reset, ["p2:2026-12_001.jsonl"]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_active_part_that_is_not_online_empties_nothing() {
    let env = Env::start(true).await;
    switched(&env).await;
    let before = count(&env, "SELECT count(*) FROM messages").await;
    std::fs::remove_file(env.parts.path().join("2/part.json")).unwrap();
    env.pass().await;
    assert_eq!(count(&env, "SELECT count(*) FROM messages").await, before);
    assert_eq!(
        count(&env, "SELECT count(*) FROM archive_progress").await,
        4
    );

    std::fs::remove_dir_all(env.parts.path().join("2")).unwrap();
    env.pass().await;
    assert_eq!(count(&env, "SELECT count(*) FROM messages").await, before);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_sealed_part_that_is_not_online_empties_nothing() {
    let env = Env::start(true).await;
    switched(&env).await;
    let before = count(&env, "SELECT count(*) FROM messages").await;
    let away = env.parts.path().join("part-one-away");
    std::fs::rename(env.archive.path(), &away).unwrap();
    env.pass().await;
    assert_eq!(count(&env, "SELECT count(*) FROM messages").await, before);
    assert_eq!(
        count(&env, "SELECT count(*) FROM archive_progress").await,
        4
    );
    std::fs::rename(&away, env.archive.path()).unwrap();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_registry_that_cannot_be_read_ends_the_pass_and_drops_nothing() {
    let env = Env::start(true).await;
    switched(&env).await;
    std::fs::write(env.config.path().join("storage.toml"), "installation = [").unwrap();
    let outcome = env.engine.pass(true, &CancellationToken::new()).await;
    assert!(outcome.is_err());
    assert_eq!(count(&env, "SELECT count(*) FROM messages").await, 3);
    assert_eq!(
        count(&env, "SELECT count(*) FROM archive_progress").await,
        4
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_file_trimmed_from_the_active_part_takes_only_its_own_rows() {
    let env = Env::start(true).await;
    switched(&env).await;
    env.write_chat_in(
        2,
        &[(
            NOV_KEY,
            vec![message(2, NOV, "november text number two, as copied")],
        )],
    );
    pass_quietly(&env).await;
    assert_eq!(
        count(&env, "SELECT count(*) FROM messages WHERE msg_id = 3").await,
        0
    );
    assert_eq!(
        count(&env, "SELECT count(*) FROM messages WHERE msg_id IN (1, 2)").await,
        2
    );
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM archive_progress WHERE part = 'p2:2026-12_001.jsonl'"
        )
        .await,
        0
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_part_that_only_holds_copies_is_not_read() {
    let env = Env::start(true).await;
    switched(&env).await;
    env.open_part(3, ArchiveState::Copied);
    env.write_registry(&[(1, true), (2, true), (3, true)], 2);
    env.write_chat_in(
        3,
        &[(
            DEC_KEY,
            vec![message(99, DEC, "text of a copy not yet live")],
        )],
    );
    env.pass().await;
    assert_eq!(
        count(&env, "SELECT count(*) FROM messages WHERE msg_id = 99").await,
        0
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_file_of_a_later_part_is_named_with_its_number() {
    let env = Env::start(true).await;
    part_one_alone(&env).await;
    env.open_part(2, ArchiveState::Live);
    env.write_registry(&BOTH, 2);
    env.write_file_in(2, "media/2026-12/5.ogg", b"voice bytes");
    env.write_chat_in(
        2,
        &[(
            DEC_KEY,
            vec![voice_message(5, DEC), saved(5, "media/2026-12/5.ogg", DEC)],
        )],
    );
    pass_quietly(&env).await;
    assert_eq!(
        env.scalar::<String>("SELECT file_path FROM message_media WHERE msg_id = 5")
            .await,
        "p2/example_-1001/media/2026-12/5.ogg"
    );
    assert_eq!(env.stream("MEDIA").await.len(), 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn reconcile_leaves_sealed_parts_alone_and_checks_the_active_one() {
    let env = Env::start(true).await;
    switched(&env).await;
    sqlx::query(
        "UPDATE archive_progress SET records_indexed = 999 WHERE part = '2026-10_001.jsonl'",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    let report = reconcile::run(&env.engine).await.unwrap();
    assert_eq!(report.mismatched_parts, 0);
    assert_eq!(
        count(
            &env,
            "SELECT records_indexed FROM archive_progress WHERE part = '2026-10_001.jsonl'"
        )
        .await,
        999
    );

    sqlx::query(
        "UPDATE archive_progress SET records_indexed = 999 WHERE part = 'p2:2026-12_001.jsonl'",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    let report = reconcile::run(&env.engine).await.unwrap();
    assert_eq!(report.mismatched_parts, 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn reconcile_with_the_active_part_offline_resets_nothing() {
    let env = Env::start(true).await;
    switched(&env).await;
    sqlx::query("UPDATE archive_progress SET records_indexed = 999")
        .execute(&env.pool)
        .await
        .unwrap();
    std::fs::remove_file(env.parts.path().join("2/part.json")).unwrap();
    let report = reconcile::run(&env.engine).await.unwrap();
    assert_eq!(report.mismatched_parts, 0);
    assert_eq!(
        count(
            &env,
            "SELECT count(*) FROM archive_progress WHERE head_crc IS NULL"
        )
        .await,
        0
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_older_part_read_after_the_newer_one_does_not_take_the_overlap_back() {
    let env = Env::start(true).await;
    switched(&env).await;
    sqlx::query(
        "UPDATE archive_progress SET bytes_indexed = 0, records_indexed = 0,
                head_crc = NULL, tail_crc = NULL WHERE hd_part_number(part) = 1",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    env.engine.forget_sealed();
    pass_quietly(&env).await;
    assert_eq!(archive_part(&env, 2).await, format!("p2:{NOV_KEY}"));
    assert_eq!(
        env.scalar::<String>("SELECT text FROM messages WHERE msg_id = 2")
            .await,
        "november text number two, as copied"
    );
    assert_eq!(archive_part(&env, 1).await, OCT_KEY);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_row_owned_by_no_part_is_taken_by_whichever_reads_it() {
    let env = Env::start(true).await;
    switched(&env).await;
    sqlx::query("UPDATE messages SET archive_part = NULL")
        .execute(&env.pool)
        .await
        .unwrap();
    assert_eq!(
        env.scalar::<i32>("SELECT hd_part_number(archive_part) FROM messages WHERE msg_id = 1")
            .await,
        0
    );
    JobsHandler::new(env.engine.clone())
        .reindex(job())
        .await
        .unwrap();
    pass_quietly(&env).await;
    assert_eq!(archive_part(&env, 2).await, format!("p2:{NOV_KEY}"));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_trim_in_the_active_part_gives_the_month_back_from_the_older_part() {
    let env = Env::start(true).await;
    switched(&env).await;
    env.write_chat_in(
        2,
        &[(DEC_KEY, vec![message(3, DEC, "december text number three")])],
    );
    pass_quietly(&env).await;
    pass_quietly(&env).await;
    assert_eq!(
        count(&env, "SELECT count(*) FROM messages WHERE msg_id = 2").await,
        1,
        "the older part still holds the november message"
    );
    assert_eq!(archive_part(&env, 2).await, NOV_KEY);
    assert_eq!(count(&env, "SELECT count(*) FROM messages").await, 3);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_trim_while_the_older_part_is_away_loses_nothing_and_the_message_returns_with_the_disk() {
    let env = Env::start(true).await;
    switched(&env).await;
    let away = env.parts.path().join("part-one-away");
    std::fs::rename(env.archive.path(), &away).unwrap();
    env.write_chat_in(
        2,
        &[(DEC_KEY, vec![message(3, DEC, "december text number three")])],
    );
    pass_quietly(&env).await;
    assert_eq!(
        count(&env, "SELECT count(*) FROM messages WHERE msg_id = 1").await,
        1
    );
    std::fs::rename(&away, env.archive.path()).unwrap();
    pass_quietly(&env).await;
    assert_eq!(
        count(&env, "SELECT count(*) FROM messages WHERE msg_id = 2").await,
        1
    );
}
