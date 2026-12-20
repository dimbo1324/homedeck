use server_common::gpu_lock;

use super::harness::Env;
use crate::worker::{Done, JobError};

const ALWAYS_DAY: &str = "00:00-00:00";
const ALWAYS_NIGHT: &str = "00:01-00:00";

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_recording_is_converted_transcribed_stored_and_announced() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    let job = env.recording(1, b"ogg bytes");

    assert_eq!(
        env.worker.run_job(&job, 1, false).await.unwrap(),
        Done::Transcribed
    );

    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media WHERE msg_id = 1")
            .await,
        "done"
    );
    assert_eq!(
        env.scalar::<String>("SELECT text FROM message_media WHERE msg_id = 1")
            .await,
        "привет мир"
    );
    assert_eq!(
        env.scalar::<String>("SELECT model FROM message_media WHERE msg_id = 1")
            .await,
        "gigaam-multilingual-v2-e2e-rnnt-q8_0"
    );
    assert_eq!(
        env.scalar::<String>("SELECT kind FROM media_blobs").await,
        "transcript"
    );
    assert_eq!(
        env.scalar::<String>("SELECT lang FROM media_blobs").await,
        "ru"
    );
    let events = env.enrich_events().await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, "enrich.done.transcript");
    assert_eq!(events[0].1["id"], "enrich.done.transcript:-1001:1:0");
    assert_eq!(events[0].1["payload"]["kind"], "transcript");
    assert_eq!(events[0].1["payload"]["chars"], 10);
    assert_eq!(env.engine_runs(), 1);
    let leftovers = std::fs::read_dir(env.dir.path().join("tmp"))
        .unwrap()
        .count();
    assert_eq!(leftovers, 0, "the temporary folder is removed");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_gpu_lock_is_free_again_after_a_job_and_after_a_failed_one() {
    let env = Env::start("exit 5").await;
    env.server_toml(ALWAYS_DAY, 20);
    let job = env.recording(1, b"x");
    assert!(env.worker.run_job(&job, 1, false).await.is_err());
    let guard = gpu_lock::try_acquire(&env.bus, "check").await.unwrap();
    guard.release().await;
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_same_file_again_is_answered_from_the_blob_without_the_engine() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    let first = env.recording(1, b"same bytes");
    env.worker.run_job(&first, 1, false).await.unwrap();
    let mut second = env.recording(2, b"same bytes");
    second.sha256 = first.sha256.clone();

    assert_eq!(
        env.worker.run_job(&second, 1, false).await.unwrap(),
        Done::Reused
    );
    assert_eq!(env.engine_runs(), 1, "no GPU work for the second one");
    assert_eq!(
        env.scalar::<String>("SELECT text FROM message_media WHERE msg_id = 2")
            .await,
        "привет мир"
    );
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media WHERE msg_id = 2")
            .await,
        "done"
    );
    let events = env.enrich_events().await;
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].1["payload"]["media"]["msg_id"], 2);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_long_recording_by_day_is_deferred_and_a_short_one_is_not() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 0);
    let job = env.recording(1, b"long one");
    assert_eq!(
        env.worker.run_job(&job, 1, false).await.unwrap(),
        Done::Deferred
    );
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media")
            .await,
        "deferred"
    );
    assert_eq!(env.engine_runs(), 0);
    assert!(env.enrich_events().await.is_empty());

    env.server_toml(ALWAYS_DAY, 20);
    let short = env.recording(2, b"short one");
    assert_eq!(
        env.worker.run_job(&short, 1, false).await.unwrap(),
        Done::Transcribed
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn at_night_a_long_recording_runs_at_once() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_NIGHT, 0);
    let job = env.recording(1, b"long one");
    assert_eq!(
        env.worker.run_job(&job, 1, false).await.unwrap(),
        Done::Transcribed
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_engine_failure_is_retried_and_the_last_attempt_fails_the_message() {
    let env = Env::start("exit 5").await;
    env.server_toml(ALWAYS_DAY, 20);
    let job = env.recording(1, b"x");

    let first = env.worker.run_job(&job, 1, false).await.unwrap_err();
    assert!(matches!(first, JobError::Retry(_)));
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM message_media")
            .await,
        0,
        "nothing recorded yet"
    );
    assert!(env.enrich_events().await.is_empty());

    let last = env.worker.run_job(&job, 3, false).await.unwrap_err();
    assert!(matches!(last, JobError::Fatal(_)));
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media")
            .await,
        "failed"
    );
    assert!(
        env.scalar::<bool>("SELECT error IS NOT NULL FROM message_media")
            .await
    );
    let events = env.enrich_events().await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, "enrich.done.failed");
    assert_eq!(events[0].1["payload"]["stage"], "transcribe");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_missing_recording_fails_at_once() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    let mut job = env.recording(1, b"x");
    job.file_path = "chat/media/gone.ogg".into();
    let error = env.worker.run_job(&job, 1, false).await.unwrap_err();
    assert!(matches!(error, JobError::Fatal(_)));
    assert_eq!(
        env.scalar::<String>("SELECT status FROM message_media")
            .await,
        "failed"
    );
    assert_eq!(env.engine_runs(), 0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_path_that_leaves_the_archive_is_refused() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    std::fs::write(env.dir.path().join("secret.ogg"), b"s").unwrap();
    let mut job = env.recording(1, b"x");
    job.file_path = "../secret.ogg".into();
    assert!(matches!(
        env.worker.run_job(&job, 1, false).await.unwrap_err(),
        JobError::Fatal(_)
    ));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_missing_model_is_a_fatal_error_naming_the_file() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    std::fs::remove_file(
        env.worker
            .engine
            .models_dir
            .join("gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf"),
    )
    .unwrap();
    let job = env.recording(1, b"x");
    let JobError::Fatal(reason) = env.worker.run_job(&job, 1, false).await.unwrap_err() else {
        panic!("not fatal");
    };
    assert!(
        reason.contains("gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf"),
        "{reason}"
    );
    assert_eq!(env.engine_runs(), 0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_language_picks_the_engine_backend() {
    let env = Env::start(
        r#"echo "$@" >> "$(dirname "$0")/engine-args"
while [ $# -gt 0 ]; do [ "$1" = "-of" ] && base="$2"; shift; done
printf '{"transcription":[{"text":"ok"}]}' > "$base.json""#,
    )
    .await;
    env.server_toml(ALWAYS_DAY, 20);
    let russian = env.recording(1, b"ru");
    env.worker.run_job(&russian, 1, false).await.unwrap();
    let mut spanish = env.recording(2, b"es");
    spanish.lang_hint = Some("es".into());
    env.worker.run_job(&spanish, 1, false).await.unwrap();
    let mut unknown = env.recording(3, b"??");
    unknown.lang_hint = None;
    env.worker.run_job(&unknown, 1, false).await.unwrap();
    let args = std::fs::read_to_string(env.dir.path().join("engine-args")).unwrap();
    let lines: Vec<&str> = args.lines().collect();
    assert!(lines[0].contains("--backend gigaam-mlv2") && lines[0].contains("-l ru"));
    assert!(lines[1].contains("--backend whisper") && lines[1].contains("-l es"));
    assert!(lines[2].contains("--backend whisper") && lines[2].contains("-l auto"));
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_cancelled_wait_for_the_gpu_is_retried_not_failed() {
    let env = Env::start(Env::ANSWER).await;
    env.server_toml(ALWAYS_DAY, 20);
    let held = gpu_lock::try_acquire(&env.bus, "somebody else")
        .await
        .unwrap();
    let job = env.recording(1, b"x");
    let worker = env.worker.clone();
    let stopper = worker.cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        stopper.cancel();
    });
    let error = worker.run_job(&job, 1, false).await.unwrap_err();
    assert!(matches!(error, JobError::Retry(_)));
    assert_eq!(
        env.scalar::<i64>("SELECT count(*) FROM message_media WHERE status = 'failed'")
            .await,
        0
    );
    held.release().await;
}
