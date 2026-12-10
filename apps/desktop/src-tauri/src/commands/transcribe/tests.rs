use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use homedeck_transcribe::{
    JobResult, JobStatus, OutputFile, OutputKind, Stage, TranscribeError, TranscribeEvent,
    TranscribeOptions, TranscribeReport,
};
use homedeck_transcribe_updates::UpdateError;

use super::run::finish_of;
use super::*;
use crate::dto::{TranscribeEventPayload, TranscribeFinishedEvent};
use crate::state::{RunRegistry, TranscribeActivity, TranscribeActivityKind};

const PATIENCE: Duration = Duration::from_secs(60);
const SETTLE: Duration = Duration::from_millis(300);

fn report(batch: Option<&str>, jobs: Vec<JobResult>, cancelled: bool) -> TranscribeReport {
    TranscribeReport {
        schema_version: homedeck_transcribe::REPORT_SCHEMA_VERSION,
        started_utc: "2026-12-10T10:00:00Z".to_string(),
        finished_utc: "2026-12-10T10:05:00Z".to_string(),
        batch_folder: batch.map(str::to_string),
        jobs,
        cancelled,
    }
}

fn job(status: JobStatus, markdown: &str) -> JobResult {
    JobResult {
        job: 0,
        status,
        outputs: vec![OutputFile {
            kind: OutputKind::Markdown,
            path: markdown.to_string(),
        }],
        error_code: None,
        error: None,
        warnings: Vec::new(),
        device_used: None,
        elapsed_secs: 1.0,
        duration_secs: Some(2.0),
        speakers: None,
        segments: 1,
    }
}

fn finished(
    ok: bool,
    cancelled: bool,
    result: Option<TranscribeReport>,
) -> TranscribeFinishedEvent {
    TranscribeFinishedEvent {
        run_id: "run-1".to_string(),
        ok,
        cancelled,
        error: None,
        error_code: None,
        result,
    }
}

#[test]
fn the_folder_shown_is_the_batch_folder_or_the_one_recordings_folder() {
    let one = finished(
        true,
        false,
        Some(report(
            None,
            vec![job(JobStatus::Done, "/out/talk/talk.md")],
            false,
        )),
    );
    assert_eq!(folder_to_reveal(&one), Some(PathBuf::from("/out/talk")));

    let several = finished(
        true,
        false,
        Some(report(
            Some("/out/homedeck-transcripts_2026-12-10T10-00-00Z"),
            vec![job(JobStatus::Done, "/out/x/a/a.md")],
            false,
        )),
    );
    assert_eq!(
        folder_to_reveal(&several),
        Some(PathBuf::from(
            "/out/homedeck-transcripts_2026-12-10T10-00-00Z"
        ))
    );
}

#[test]
fn nothing_is_shown_for_a_cancelled_failed_or_empty_run() {
    let done = || {
        Some(report(
            None,
            vec![job(JobStatus::Done, "/out/a/a.md")],
            false,
        ))
    };
    assert_eq!(folder_to_reveal(&finished(true, true, done())), None);
    assert_eq!(folder_to_reveal(&finished(false, false, None)), None);
    let all_failed = Some(report(
        None,
        vec![job(JobStatus::Failed, "/out/a/a.md")],
        false,
    ));
    assert_eq!(folder_to_reveal(&finished(true, false, all_failed)), None);
}

#[test]
fn a_refusal_and_a_panic_each_become_one_coded_finished_event() {
    let cancel = homedeck_core::CancellationToken::new();
    let refused = finish_of("run-1", &cancel, || Err(TranscribeError::NoInputs));
    assert!(!refused.ok);
    assert_eq!(refused.error_code, Some(code::NO_INPUTS));

    let cancelled = finish_of("run-1", &cancel, || Err(TranscribeError::Cancelled));
    assert!(cancelled.cancelled);

    let panicked = finish_of("run-1", &cancel, || panic!("boom"));
    assert_eq!(panicked.error_code, Some(code::STOPPED_UNEXPECTEDLY));
    assert_eq!(panicked.error.as_deref(), Some(STOPPED_UNEXPECTEDLY));
}

#[test]
fn every_code_the_crates_refuse_with_is_one_the_frontend_translates() {
    use homedeck_transcribe::TranscribeError as T;
    let path = PathBuf::from("x");
    let transcribe = [
        T::NoInputs,
        T::BadLanguage("x".into()),
        T::UnknownModel("x".into()),
        T::ModelNoLanguage {
            model: "m".into(),
            language: "xx".into(),
        },
        T::NoModelForLanguage("xx".into()),
        T::ModelIncompatible {
            model: "m".into(),
            reason: "r".into(),
        },
        T::ModelNotInstalled(path.clone()),
        T::EngineMissing(path.clone()),
        T::FfmpegMissing("ffmpeg"),
        T::CompanionMissing(path.clone()),
        T::NonAsciiTools(path.clone()),
        T::NoDestination,
        T::Destination {
            path: path.clone(),
            reason: "r".into(),
        },
        T::BadParallel { got: 0, max: 10 },
        T::HotwordsMissing(path),
        T::Cancelled,
        T::Io {
            context: "c".into(),
            source: std::io::ErrorKind::Other.into(),
        },
    ];
    for error in transcribe {
        let coded = CommandError::from(error).code.unwrap();
        assert!(code::ALL.contains(&coded), "{coded} is not listed");
    }

    let updates = [
        UpdateError::HostNotAllowed { url: "u".into() },
        UpdateError::Network {
            url: "u".into(),
            reason: "r".into(),
        },
        UpdateError::HttpStatus {
            url: "u".into(),
            status: 500,
        },
        UpdateError::BadMetadata {
            source_name: "s".into(),
            reason: "r".into(),
        },
        UpdateError::ChecksumMismatch {
            item: "i".into(),
            expected: "e".into(),
            actual: "a".into(),
        },
        UpdateError::NoChecksum { item: "i".into() },
        UpdateError::NoAsset {
            asset: "a".into(),
            version: "v".into(),
        },
        UpdateError::Extract {
            item: "i".into(),
            reason: "r".into(),
        },
        UpdateError::SmokeTest {
            version: "v".into(),
            reason: "r".into(),
        },
        UpdateError::NothingToRollBack { item: "i".into() },
        UpdateError::NotInCheck { item: "i".into() },
        UpdateError::Cancelled,
        UpdateError::Io {
            context: "c".into(),
            source: std::io::ErrorKind::Other.into(),
        },
    ];
    for error in updates {
        let coded = CommandError::from(error).code.unwrap();
        assert!(code::ALL.contains(&coded), "{coded} is not listed");
    }
}

#[test]
fn an_event_payload_is_the_event_with_its_run_id_beside_the_kind() {
    let payload = TranscribeEventPayload {
        run_id: "run-7".to_string(),
        event: TranscribeEvent::Stage {
            job: 2,
            stage: Stage::Recognising,
            pid: Some(42),
            process: Some(homedeck_transcribe::ProcessKind::Engine),
        },
    };
    let json = serde_json::to_value(&payload).unwrap();
    assert_eq!(json["run_id"], "run-7");
    assert_eq!(json["kind"], "stage");
    assert_eq!(json["stage"], "recognising");
    assert_eq!(json["process"], "engine");
    assert_eq!(json["pid"], 42);
}

#[test]
fn the_module_does_one_thing_at_a_time() {
    let activity = TranscribeActivity::default();
    assert!(activity.begin("run-1", TranscribeActivityKind::Transcription));
    assert!(!activity.begin("run-2", TranscribeActivityKind::Update));
    activity.end("run-2");
    assert_eq!(
        activity.current(),
        Some(TranscribeActivityKind::Transcription)
    );
    activity.end("run-1");
    assert_eq!(activity.current(), None);
    assert!(activity.begin("run-3", TranscribeActivityKind::Comparison));
}

type Finished = Receiver<TranscribeFinishedEvent>;
type Events = Arc<Mutex<Vec<TranscribeEventPayload>>>;

fn spawn(
    runs: &Arc<RunRegistry>,
    activity: &Arc<TranscribeActivity>,
    options: TranscribeOptions,
) -> CommandResult<(String, Finished, Events)> {
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&events);
    let (sender, receiver) = channel();
    let run_id = spawn_transcription(
        Arc::clone(runs),
        Arc::clone(activity),
        options,
        Default::default(),
        Duration::from_millis(50),
        move |event| seen.lock().unwrap().push(event),
        |_| {},
        move |event| sender.send(event).unwrap(),
    )?;
    Ok((run_id, receiver, events))
}

fn exactly_one(receiver: &Finished) -> TranscribeFinishedEvent {
    let finished = receiver.recv_timeout(PATIENCE).unwrap();
    match receiver.recv_timeout(SETTLE) {
        Err(RecvTimeoutError::Disconnected | RecvTimeoutError::Timeout) => {}
        Ok(second) => panic!("a second finished event: {second:?}"),
    }
    finished
}

#[test]
fn a_refused_run_ends_once_and_frees_the_module_and_the_registry() {
    let runs = Arc::new(RunRegistry::default());
    let activity = Arc::new(TranscribeActivity::default());
    let destination = tempfile::tempdir().unwrap();
    let options = TranscribeOptions {
        language: "ru".to_string(),
        destination: Some(destination.path().to_path_buf()),
        ..TranscribeOptions::default()
    };

    let (run_id, finished, _) = spawn(&runs, &activity, options.clone()).unwrap();
    let finished = exactly_one(&finished);
    assert_eq!(finished.run_id, run_id);
    assert!(!finished.ok);
    assert!(finished.error_code.is_some());
    assert!(!runs.is_running(&run_id));
    assert_eq!(activity.current(), None);

    assert!(activity.begin("held", TranscribeActivityKind::Update));
    let refused = spawn(&runs, &activity, options).unwrap_err();
    assert_eq!(refused.code, Some(code::TRANSCRIBE_BUSY));
}

#[test]
fn a_destination_must_be_absolute() {
    assert_eq!(
        validate_destination(Some(std::path::Path::new("relative")))
            .unwrap_err()
            .code,
        Some(code::NOT_ABSOLUTE)
    );
    assert_eq!(
        validate_destination(None).unwrap_err().code,
        Some(code::NO_DEFAULT_FOLDER)
    );
    let absolute = std::env::temp_dir();
    assert!(validate_destination(Some(&absolute)).is_ok());
}

#[test]
fn an_update_installs_only_what_this_process_last_checked_for_that_folder() {
    use homedeck_transcribe_updates::{CatalogUpdate, ItemState, UpdateCheck};
    let check = UpdateCheck {
        checked_utc: "2026-12-10T20:00:00Z".to_string(),
        engines: Vec::new(),
        files: Vec::new(),
        catalog: CatalogUpdate {
            state: ItemState::UpToDate,
            installed_sha256: None,
            latest_sha256: None,
            added_models: Vec::new(),
            error: None,
        },
        news: Vec::new(),
        news_errors: Vec::new(),
    };
    let activity = TranscribeActivity::default();
    let root = std::path::Path::new("/tools");
    assert!(!activity.is_last_check(root, &check));

    activity.remember_check(root, &check);
    assert!(activity.is_last_check(root, &check));
    assert!(!activity.is_last_check(std::path::Path::new("/elsewhere"), &check));

    let mut tampered = check.clone();
    tampered.catalog.latest_sha256 = Some("0".repeat(64));
    assert!(!activity.is_last_check(root, &tampered));
}
