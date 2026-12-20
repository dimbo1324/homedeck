use tokio_util::sync::CancellationToken;

use super::harness::Env;
use crate::night::drain;
use crate::store;

const ALWAYS_DAY: &str = "00:00-00:00";
const ALWAYS_NIGHT: &str = "00:01-00:00";

#[tokio::test]
#[ignore = "needs Docker"]
async fn by_day_the_deferred_recordings_wait() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    store::mark_deferred(&env.pool, &env.recording(1, b"a"), Some(1800.0))
        .await
        .unwrap();
    assert_eq!(drain(&env.worker, &CancellationToken::new()).await, 0);
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media")
            .await,
        "deferred"
    );
    assert_eq!(env.engine_runs(), 0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn by_night_they_are_processed_oldest_first_until_none_is_left() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_NIGHT, 20);
    store::mark_deferred(&env.pool, &env.recording(19, b"late"), Some(1500.0))
        .await
        .unwrap();
    store::mark_deferred(&env.pool, &env.recording(2, b"early"), Some(1800.0))
        .await
        .unwrap();
    assert_eq!(drain(&env.worker, &CancellationToken::new()).await, 2);
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM message_media WHERE status = 'done'")
            .await,
        2
    );
    let first: i64 = env
        .scalar("SELECT msg_id FROM message_media ORDER BY processed_at LIMIT 1")
        .await;
    assert_eq!(first, 2, "the older message went first");
    assert_eq!(env.enrich_events().await.len(), 2);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_night_job_that_fails_is_marked_failed_and_the_queue_goes_on() {
    let env = Env::start("exit 5").await;
    env.server_toml(ALWAYS_NIGHT, 20);
    store::mark_deferred(&env.pool, &env.recording(1, b"a"), Some(1800.0))
        .await
        .unwrap();
    store::mark_deferred(&env.pool, &env.recording(2, b"b"), Some(1800.0))
        .await
        .unwrap();
    assert_eq!(drain(&env.worker, &CancellationToken::new()).await, 2);
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM message_media WHERE status = 'failed'")
            .await,
        2
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_cancelled_loop_starts_nothing() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_NIGHT, 20);
    store::mark_deferred(&env.pool, &env.recording(1, b"a"), Some(1800.0))
        .await
        .unwrap();
    let cancel = CancellationToken::new();
    cancel.cancel();
    assert_eq!(drain(&env.worker, &cancel).await, 0);
    assert_eq!(env.engine_runs(), 0);
}
