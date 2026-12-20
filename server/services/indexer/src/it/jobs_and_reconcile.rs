use server_common::events::ReindexJob;

use super::harness::{CHAT, Env, message};
use crate::jobs::JobsHandler;
use crate::reconcile;

const OCT: &str = "2026-10-05T10:00:00Z";
const NOV: &str = "2026-11-30T15:04:05Z";

async fn indexed(env: &Env) {
    env.write_chat(&[
        (
            "2026-10_001",
            vec![message(1, OCT, "an october message with text")],
        ),
        (
            "2026-11_001",
            vec![message(2, NOV, "a november message with text")],
        ),
    ]);
    env.pass().await;
}

fn job(chat_id: Option<i64>, from: Option<&str>) -> ReindexJob {
    ReindexJob {
        chat_id,
        from: from.map(|f| f.parse().unwrap()),
        requested_by: "test".into(),
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_reindex_resets_the_marks_and_the_next_pass_reads_everything_again() {
    let env = Env::start(true).await;
    indexed(&env).await;
    let handler = JobsHandler::new(env.engine.clone());
    handler.reindex(job(Some(CHAT), None)).await.unwrap();
    assert_eq!(
        env.scalar::<i64>(
            "SELECT count(*) FROM archive_progress WHERE head_crc IS NULL AND bytes_indexed = 0"
        )
        .await,
        2
    );
    assert_eq!(
        env.scalar::<String>("SELECT state_hash FROM archive_state")
            .await,
        ""
    );
    sqlx::query("DELETE FROM messages")
        .execute(&env.pool)
        .await
        .unwrap();
    env.engine
        .pass(false, &tokio_util::sync::CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM messages").await,
        2,
        "rebuilt from the archive alone"
    );
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM archive_progress WHERE head_crc IS NOT NULL")
            .await,
        2
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_reindex_from_a_date_resets_only_the_parts_from_that_month_on() {
    let env = Env::start(true).await;
    indexed(&env).await;
    let handler = JobsHandler::new(env.engine.clone());
    handler
        .reindex(job(None, Some("2026-11-15T00:00:00Z")))
        .await
        .unwrap();
    let reset: Vec<String> =
        sqlx::query_scalar("SELECT part FROM archive_progress WHERE head_crc IS NULL")
            .fetch_all(&env.pool)
            .await
            .unwrap();
    assert_eq!(reset, ["2026-11_001.jsonl"]);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_reindex_of_another_chat_touches_nothing() {
    let env = Env::start(true).await;
    indexed(&env).await;
    let handler = JobsHandler::new(env.engine.clone());
    handler.reindex(job(Some(-5), None)).await.unwrap();
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM archive_progress WHERE head_crc IS NULL")
            .await,
        0
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn reconcile_leaves_a_consistent_index_alone() {
    let env = Env::start(true).await;
    indexed(&env).await;
    let report = reconcile::run(&env.engine).await.unwrap();
    assert_eq!((report.mismatched_parts, report.lagging_parts), (0, 0));
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM archive_progress WHERE head_crc IS NULL")
            .await,
        0
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn reconcile_resets_a_part_whose_record_count_disagrees_with_the_state() {
    let env = Env::start(true).await;
    indexed(&env).await;
    sqlx::query(
        "UPDATE archive_progress SET records_indexed = 999 WHERE part = '2026-11_001.jsonl'",
    )
    .execute(&env.pool)
    .await
    .unwrap();
    let report = reconcile::run(&env.engine).await.unwrap();
    assert_eq!(report.mismatched_parts, 1);
    assert_eq!(
        env.scalar::<i64>(
            "SELECT bytes_indexed FROM archive_progress WHERE part = '2026-11_001.jsonl'"
        )
        .await,
        0
    );
    env.engine
        .pass(false, &tokio_util::sync::CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        env.scalar::<i64>(
            "SELECT records_indexed FROM archive_progress WHERE part = '2026-11_001.jsonl'"
        )
        .await,
        1
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn reconcile_resets_a_part_whose_message_ids_are_missing_from_the_database() {
    let env = Env::start(true).await;
    indexed(&env).await;
    sqlx::query("DELETE FROM messages WHERE msg_id = 2")
        .execute(&env.pool)
        .await
        .unwrap();
    let report = reconcile::run(&env.engine).await.unwrap();
    assert_eq!(report.mismatched_parts, 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn reconcile_only_counts_a_part_the_poller_has_not_caught_up_with() {
    let env = Env::start(true).await;
    indexed(&env).await;
    env.write_chat(&[
        (
            "2026-10_001",
            vec![message(1, OCT, "an october message with text")],
        ),
        (
            "2026-11_001",
            vec![
                message(2, NOV, "a november message with text"),
                message(3, NOV, "a new late message"),
            ],
        ),
    ]);
    let report = reconcile::run(&env.engine).await.unwrap();
    assert_eq!((report.mismatched_parts, report.lagging_parts), (0, 1));
}
