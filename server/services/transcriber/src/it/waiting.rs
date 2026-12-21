//! A recording whose part is not online waits; when the part is back it is taken up.

use tokio_util::sync::CancellationToken;

use super::harness::Env;
use crate::night::drain;
use crate::store;
use crate::waiting::resume;
use crate::worker::{Done, JobError};

const ALWAYS_DAY: &str = "00:00-00:00";
const ALWAYS_NIGHT: &str = "00:01-00:00";

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_recording_of_a_part_that_is_gone_waits_and_is_never_failed() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    env.open_part_two(true);
    let job = env.recording_in_part_two(1, b"ogg bytes");
    env.pull_part_two();

    assert_eq!(
        env.worker.run_job(&job, 3, false).await.unwrap(),
        Done::WaitingForPart
    );
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media WHERE msg_id = 1")
            .await,
        "deferred"
    );
    assert_eq!(
        env.scalar::<String>("SELECT error FROM message_media WHERE msg_id = 1")
            .await,
        "part_offline"
    );
    assert_eq!(
        env.scalar::<i32>("SELECT attempts FROM message_media WHERE msg_id = 1")
            .await,
        0
    );
    assert_eq!(env.engine_runs(), 0);
    assert!(env.enrich_events().await.is_empty());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_registry_that_cannot_be_read_is_retried_and_leaves_no_trace() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    env.open_part_two(true);
    let job = env.recording_in_part_two(1, b"ogg bytes");
    std::fs::write(
        env.dir.path().join("config/storage.toml"),
        "installation = [",
    )
    .unwrap();

    assert!(matches!(
        env.worker.run_job(&job, 3, false).await.unwrap_err(),
        JobError::Retry(_)
    ));
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM message_media")
            .await,
        0
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_waiting_recording_is_left_alone_while_its_part_is_away_and_done_when_it_is_back() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    env.open_part_two(true);
    let job = env.recording_in_part_two(1, b"ogg bytes");
    env.pull_part_two();
    env.worker.run_job(&job, 1, false).await.unwrap();

    assert_eq!(resume(&env.worker, &CancellationToken::new()).await, 0);
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media WHERE msg_id = 1")
            .await,
        "deferred"
    );

    env.open_part_two(true);
    env.recording_in_part_two(1, b"ogg bytes");
    assert_eq!(resume(&env.worker, &CancellationToken::new()).await, 1);
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media WHERE msg_id = 1")
            .await,
        "done"
    );
    assert!(
        env.scalar::<bool>("SELECT error IS NULL FROM message_media WHERE msg_id = 1")
            .await
    );
    assert_eq!(env.engine_runs(), 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_recording_that_waits_for_a_part_is_not_in_the_night_queue() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_NIGHT, 20);
    env.open_part_two(true);
    let job = env.recording_in_part_two(1, b"ogg bytes");
    env.pull_part_two();
    env.worker.run_job(&job, 1, true).await.unwrap();

    assert!(store::next_deferred(&env.pool).await.unwrap().is_none());
    assert_eq!(drain(&env.worker, &CancellationToken::new()).await, 0);
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media WHERE msg_id = 1")
            .await,
        "deferred"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_night_job_whose_part_left_in_the_meantime_goes_back_to_waiting_and_the_queue_ends() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_NIGHT, 20);
    env.open_part_two(true);
    let job = env.recording_in_part_two(1, b"ogg bytes");
    store::mark_deferred(&env.pool, &job, Some(1800.0))
        .await
        .unwrap();
    env.pull_part_two();

    assert_eq!(drain(&env.worker, &CancellationToken::new()).await, 1);
    assert_eq!(
        env.scalar::<String>("SELECT error FROM message_media WHERE msg_id = 1")
            .await,
        "part_offline"
    );
    assert_eq!(drain(&env.worker, &CancellationToken::new()).await, 0);
    assert_eq!(env.engine_runs(), 0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_long_recording_whose_part_came_back_goes_on_to_wait_for_the_night() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    env.open_part_two(true);
    let mut job = env.recording_in_part_two(1, b"ogg bytes");
    job.duration_s = Some(1800.0);
    env.pull_part_two();
    env.worker.run_job(&job, 1, false).await.unwrap();

    env.open_part_two(true);
    env.recording_in_part_two(1, b"ogg bytes");
    assert_eq!(resume(&env.worker, &CancellationToken::new()).await, 1);
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media WHERE msg_id = 1")
            .await,
        "deferred"
    );
    assert!(
        env.scalar::<bool>("SELECT error IS NULL FROM message_media WHERE msg_id = 1")
            .await
    );
    assert_eq!(env.engine_runs(), 0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_recording_of_a_part_the_registry_does_not_know_fails_for_what_it_is() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    let mut job = env.recording(1, b"ogg bytes");
    job.file_path = "p7/chat/media/1.ogg".into();
    assert!(matches!(
        env.worker.run_job(&job, 1, false).await.unwrap_err(),
        JobError::Fatal(_)
    ));
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media WHERE msg_id = 1")
            .await,
        "failed"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn rows_of_a_part_that_stays_away_do_not_crowd_out_those_of_a_part_that_is_back() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    env.open_part_two(true);
    let job = env.recording_in_part_two(1, b"ogg bytes");
    env.pull_part_two();
    env.worker.run_job(&job, 1, false).await.unwrap();
    let first = env.recording(300, b"in part one");
    store::mark_waiting(&env.pool, &first).await.unwrap();
    let waiting = store::waiting_for_part(&env.pool, 1, &[2]).await.unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].msg_id, 300);
    assert_eq!(
        store::waiting_for_part(&env.pool, 5, &[])
            .await
            .unwrap()
            .len(),
        2
    );
}
