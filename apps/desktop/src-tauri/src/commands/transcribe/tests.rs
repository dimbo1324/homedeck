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
fn every_invalid_option_ends_the_run_once_with_its_stable_code() {
    let destination = tempfile::tempdir().unwrap();
    let valid = TranscribeOptions {
        inputs: vec![destination.path().join("talk.mp3")],
        language: "ru".to_string(),
        destination: Some(destination.path().to_path_buf()),
        ..TranscribeOptions::default()
    };
    type Change = Box<dyn Fn(&mut TranscribeOptions)>;
    let cases: Vec<(&str, Change)> = vec![
        ("no_inputs", Box::new(|o| o.inputs.clear())),
        ("bad_language", Box::new(|o| o.language = "RU".into())),
        ("bad_language", Box::new(|o| o.language = String::new())),
        ("bad_parallel", Box::new(|o| o.parallel = 0)),
        ("bad_parallel", Box::new(|o| o.parallel = 11)),
        ("no_destination", Box::new(|o| o.destination = None)),
        (
            "no_destination",
            Box::new(|o| o.destination = Some(PathBuf::new())),
        ),
        (
            "destination",
            Box::new(|o| o.destination = Some(PathBuf::from("relative"))),
        ),
        (
            "hotwords_missing",
            Box::new(|o| o.hotwords_file = Some(o.inputs[0].with_extension("hot"))),
        ),
    ];
    for (expected, change) in cases {
        let runs = Arc::new(RunRegistry::default());
        let activity = Arc::new(TranscribeActivity::default());
        let mut options = valid.clone();
        change(&mut options);
        let (run_id, receiver, _) = spawn(&runs, &activity, options).unwrap();
        let finished = exactly_one(&receiver);
        assert_eq!(finished.run_id, run_id);
        assert!(!finished.ok, "{expected}");
        assert_eq!(finished.error_code, Some(expected), "{expected}");
        assert!(!runs.is_running(&run_id));
        assert_eq!(activity.current(), None);
    }
}

#[test]
fn the_highest_allowed_parallelism_passes_the_option_checks() {
    let destination = tempfile::tempdir().unwrap();
    let runs = Arc::new(RunRegistry::default());
    let activity = Arc::new(TranscribeActivity::default());
    for parallel in [1, 10] {
        let options = TranscribeOptions {
            inputs: vec![destination.path().join("talk.mp3")],
            language: "ru".to_string(),
            destination: Some(destination.path().to_path_buf()),
            parallel,
            ..TranscribeOptions::default()
        };
        let (_, receiver, _) = spawn(&runs, &activity, options).unwrap();
        let finished = exactly_one(&receiver);
        assert_ne!(finished.error_code, Some("bad_parallel"), "{parallel}");
    }
}

#[test]
fn a_run_is_refused_while_a_comparison_or_an_update_is_active() {
    for kind in [
        TranscribeActivityKind::Comparison,
        TranscribeActivityKind::Update,
    ] {
        let runs = Arc::new(RunRegistry::default());
        let activity = Arc::new(TranscribeActivity::default());
        assert!(activity.begin("held", kind));
        let refused = spawn(&runs, &activity, TranscribeOptions::default()).unwrap_err();
        assert_eq!(refused.code, Some(code::TRANSCRIBE_BUSY));
        assert_eq!(activity.current(), Some(kind));
    }
}

#[test]
fn a_comparison_ends_once_with_a_code_and_frees_the_module() {
    use homedeck_transcribe::CompareOptions;
    let missing = tempfile::tempdir().unwrap().path().join("gone.mp3");
    let cases = [
        ("bad_language", "RU", missing.clone()),
        ("no_inputs", "ru", missing),
    ];
    for (expected, language, input) in cases {
        let runs = Arc::new(RunRegistry::default());
        let activity = Arc::new(TranscribeActivity::default());
        let (sender, receiver) = channel();
        let run_id = compare::spawn_comparison(
            Arc::clone(&runs),
            Arc::clone(&activity),
            CompareOptions {
                input,
                language: language.to_string(),
                ..CompareOptions::default()
            },
            Default::default(),
            |_| {},
            move |event| sender.send(event).unwrap(),
        )
        .unwrap();
        let finished = receiver.recv_timeout(PATIENCE).unwrap();
        assert_eq!(finished.run_id, run_id);
        assert!(!finished.ok);
        assert_eq!(finished.error_code, Some(expected));
        assert!(receiver.recv_timeout(SETTLE).is_err());
        assert!(!runs.is_running(&run_id));
        assert_eq!(activity.current(), None);
    }
}

#[test]
fn a_comparison_is_refused_while_the_module_is_busy() {
    let runs = Arc::new(RunRegistry::default());
    let activity = Arc::new(TranscribeActivity::default());
    assert!(activity.begin("held", TranscribeActivityKind::Transcription));
    let refused = compare::spawn_comparison(
        runs,
        Arc::clone(&activity),
        homedeck_transcribe::CompareOptions::default(),
        Default::default(),
        |_| {},
        |_| panic!("a refused comparison never finishes"),
    )
    .unwrap_err();
    assert_eq!(refused.code, Some(code::TRANSCRIBE_BUSY));
}

#[test]
fn a_cancelled_run_reports_cancelled_even_when_the_report_says_otherwise() {
    let cancel = homedeck_core::CancellationToken::new();
    cancel.cancel();
    let done = finish_of("run-1", &cancel, || {
        Ok(report(
            None,
            vec![job(JobStatus::Done, "/out/a/a.md")],
            false,
        ))
    });
    assert!(done.ok && done.cancelled);

    let by_report = finish_of("run-1", &homedeck_core::CancellationToken::new(), || {
        Ok(report(None, Vec::new(), true))
    });
    assert!(by_report.ok && by_report.cancelled);
}

#[test]
fn a_given_tools_folder_wins_over_the_saved_one_and_blank_falls_back() {
    let saved = TranscribeSettings {
        tools_dir: Some(PathBuf::from("/saved")),
        ..TranscribeSettings::default()
    };
    assert_eq!(
        tools_setting(Some("/given".to_string()), &saved),
        Some(PathBuf::from("/given"))
    );
    for blank in ["", "   ", "\t"] {
        assert_eq!(
            tools_setting(Some(blank.to_string()), &saved),
            Some(PathBuf::from("/saved"))
        );
    }
    assert_eq!(tools_setting(None, &saved), Some(PathBuf::from("/saved")));
    let unset = TranscribeSettings::default();
    assert_eq!(tools_setting(None, &unset), None);
    assert_eq!(tools_setting(Some(" ".to_string()), &unset), None);
}

#[test]
fn an_empty_destination_is_not_absolute_and_an_absolute_missing_one_passes() {
    assert_eq!(
        validate_destination(Some(std::path::Path::new("")))
            .unwrap_err()
            .code,
        Some(code::NOT_ABSOLUTE)
    );
    let absolute_missing = std::env::temp_dir().join("homedeck-not-created-yet");
    assert!(validate_destination(Some(&absolute_missing)).is_ok());
}

#[test]
fn a_check_remembered_for_one_folder_replaces_the_previous_one() {
    use homedeck_transcribe_updates::{CatalogUpdate, ItemState, UpdateCheck};
    let make = |stamp: &str| UpdateCheck {
        checked_utc: stamp.to_string(),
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
    let first = make("2026-12-10T20:00:00Z");
    let second = make("2026-12-10T21:00:00Z");
    activity.remember_check(root, &first);
    activity.remember_check(root, &second);
    assert!(!activity.is_last_check(root, &first));
    assert!(activity.is_last_check(root, &second));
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

#[test]
fn a_saved_tools_folder_must_be_absolute() {
    let code_of =
        |path: Option<&std::path::Path>| validate_tools_dir(path).err().and_then(|e| e.code);
    assert_eq!(
        code_of(Some(std::path::Path::new("tools"))),
        Some(code::NOT_ABSOLUTE)
    );
    assert_eq!(code_of(None), None);
    let absolute = std::env::temp_dir().join("tools");
    assert_eq!(code_of(Some(&absolute)), None);
}
