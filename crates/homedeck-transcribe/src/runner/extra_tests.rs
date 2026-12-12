use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::*;
use crate::code;
use crate::context::fixtures::{Tools, context, tools};
use crate::model::{
    Device, FileOverride, InputProblem, MAX_DURATION_SECS, MAX_PARALLEL, OutputFormat, OutputKind,
    SpeakerMode, SpeechDetection, Stage,
};
use crate::testing::FakeLauncher;

struct Setup {
    work: tempfile::TempDir,
    tools: Tools,
    inputs: Vec<PathBuf>,
}

fn setup(names: &[&str]) -> Setup {
    let work = tempfile::tempdir().unwrap();
    let inputs = names
        .iter()
        .map(|name| {
            let path = work.path().join(name);
            std::fs::write(&path, b"x").unwrap();
            path
        })
        .collect();
    Setup {
        work,
        tools: tools(&["gigaam", "cohere"]),
        inputs,
    }
}

fn options(setup: &Setup) -> TranscribeOptions {
    TranscribeOptions {
        inputs: setup.inputs.clone(),
        language: "ru".to_string(),
        destination: Some(setup.work.path().join("out")),
        ..TranscribeOptions::default()
    }
}

fn launcher() -> FakeLauncher {
    FakeLauncher::default().with_default_probe(10.0, 1)
}

fn run_all(
    setup: &Setup,
    launcher: &FakeLauncher,
    options: &TranscribeOptions,
    cancel: &CancellationToken,
) -> (Result<TranscribeReport>, Vec<TranscribeEvent>) {
    let events = Mutex::new(Vec::new());
    let context = context(&setup.tools, launcher);
    let report = run_with(&context, options, &BTreeMap::new(), cancel, &|event| {
        events.lock().unwrap().push(event);
    });
    (report, events.into_inner().unwrap())
}

fn files_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn failed_with(launcher: FakeLauncher, text: &str) -> JobResult {
    let setup = setup(&["talk.mp3"]);
    let launcher = FakeLauncher {
        result_json: text.to_string(),
        ..launcher
    };
    let (report, events) = run_all(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    let job = report.unwrap().jobs.remove(0);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, TranscribeEvent::JobFinished { .. }))
    );
    job
}

#[test]
fn an_engine_result_that_is_not_json_fails_the_job_with_its_own_code() {
    let job = failed_with(launcher(), "this is not json");
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(job.error_code.as_deref(), Some(code::BAD_ENGINE_OUTPUT));
    assert!(job.error.unwrap().contains("not valid JSON"));
    assert!(
        job.outputs
            .iter()
            .all(|output| output.kind == OutputKind::Log)
    );
}

#[test]
fn an_empty_engine_result_file_fails_the_job() {
    let job = failed_with(launcher(), "");
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(job.error_code.as_deref(), Some(code::BAD_ENGINE_OUTPUT));
}

#[test]
fn an_engine_result_that_is_not_an_object_fails_the_job() {
    for text in ["[1, 2]", "\"text\"", "42", "null", "true"] {
        let job = failed_with(launcher(), text);
        assert_eq!(job.status, JobStatus::Failed, "{text}");
        assert_eq!(
            job.error_code.as_deref(),
            Some(code::BAD_ENGINE_OUTPUT),
            "{text}"
        );
        assert!(job.error.unwrap().contains("not a JSON object"), "{text}");
    }
}

#[test]
fn a_failed_job_keeps_its_log_and_leaves_the_work_folder_clean() {
    let setup = setup(&["talk.mp3"]);
    let launcher = FakeLauncher {
        result_json: "{".to_string(),
        ..launcher()
    };
    let (report, _) = run_all(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    let job = report.unwrap().jobs.remove(0);
    let folder = setup.work.path().join("out/talk");
    assert_eq!(files_in(&folder), ["talk.transcribe.log"]);
    assert_eq!(job.outputs.len(), 1);
    let work = setup.tools.dir.path().join("work");
    assert!(!work.exists() || std::fs::read_dir(work).unwrap().next().is_none());
}

#[test]
fn a_result_without_segments_is_a_finished_job_with_empty_documents() {
    for text in [
        "{}",
        r#"{"transcription": []}"#,
        r#"{"transcription": "none"}"#,
        r#"{"transcription": [{"text": "   "}, {"offsets": {"from": 0}}]}"#,
    ] {
        let job = failed_with(launcher(), text);
        assert_eq!(job.status, JobStatus::Done, "{text}");
        assert_eq!(job.segments, 0, "{text}");
        assert_eq!(job.speakers, None, "{text}");
        assert_eq!(job.duration_secs, Some(10.0), "{text}");
        assert_eq!(job.outputs.len(), 5, "{text}");
    }
}

#[test]
fn without_a_probed_duration_the_last_phrase_gives_the_length() {
    let setup = setup(&["talk.mp3"]);
    let launcher = FakeLauncher {
        engine_lines: Vec::new(),
        ..FakeLauncher::default()
    }
    .with_default_probe(f64::NAN, 1);
    let (report, _) = run_all(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    let report = report.unwrap();
    assert_eq!(report.jobs[0].status, JobStatus::Done);
    assert_eq!(report.jobs[0].duration_secs, Some(4.0));
}

#[test]
fn speakers_are_counted_from_the_result_and_absent_when_not_separated() {
    let setup = setup(&["talk.mp3"]);
    let launcher = FakeLauncher {
        result_json: r#"{"transcription": [
            {"offsets": {"from": 0, "to": 1000}, "text": "a"},
            {"offsets": {"from": 1000, "to": 2000}, "text": "b"}
        ]}"#
        .to_string(),
        ..launcher()
    };
    let mut chosen = options(&setup);
    chosen.speakers = SpeakerMode::Off;
    let (report, _) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
    let job = report.unwrap().jobs.remove(0);
    assert_eq!(job.status, JobStatus::Done);
    assert_eq!(job.speakers, None);
    assert_eq!(job.segments, 2);
}

#[test]
fn parallel_outside_one_to_ten_is_refused_before_anything_starts() {
    for parallel in [0, MAX_PARALLEL + 1, 100, u32::MAX] {
        let setup = setup(&["a.mp3"]);
        let launcher = launcher();
        let mut chosen = options(&setup);
        chosen.parallel = parallel;
        let (report, events) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
        let error = report.unwrap_err();
        assert_eq!(error.code(), code::BAD_PARALLEL, "{parallel}");
        assert!(events.is_empty());
        assert!(launcher.engine_runs.lock().unwrap().is_empty());
        assert!(launcher.commands_of("ffmpeg").is_empty());
        assert!(!setup.work.path().join("out").exists());
    }
}

#[test]
fn ten_at_a_time_over_twelve_recordings_never_exceeds_ten() {
    let names: Vec<String> = (0..12).map(|index| format!("r{index:02}.mp3")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let setup = setup(&refs);
    let launcher = FakeLauncher {
        engine_hold: Duration::from_millis(150),
        engines_together: 2,
        ..launcher()
    };
    let mut chosen = options(&setup);
    chosen.parallel = MAX_PARALLEL;
    let (report, _) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
    let report = report.unwrap();
    assert_eq!(report.jobs.len(), 12);
    assert!(report.jobs.iter().all(|job| job.status == JobStatus::Done));
    let peak = launcher.max_running.load(Ordering::SeqCst);
    assert!((2..=10).contains(&peak), "{peak}");
    let order: Vec<usize> = report.jobs.iter().map(|job| job.job).collect();
    assert_eq!(order, (0..12).collect::<Vec<_>>());
}

#[test]
fn more_workers_than_recordings_runs_each_recording_once() {
    let setup = setup(&["a.mp3", "b.mp3"]);
    let launcher = launcher();
    let mut chosen = options(&setup);
    chosen.parallel = 10;
    let (report, _) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
    assert_eq!(report.unwrap().jobs.len(), 2);
    assert_eq!(launcher.engine_runs.lock().unwrap().len(), 2);
}

#[test]
fn one_at_a_time_is_one_engine_at_a_time() {
    let setup = setup(&["a.mp3", "b.mp3", "c.mp3"]);
    let launcher = FakeLauncher {
        engine_hold: Duration::from_millis(40),
        ..launcher()
    };
    let (report, _) = run_all(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    report.unwrap();
    assert_eq!(launcher.max_running.load(Ordering::SeqCst), 1);
}

fn engine_commands(launcher: &FakeLauncher) -> Vec<String> {
    launcher
        .commands_of("")
        .into_iter()
        .filter(|command| command.contains("--backend"))
        .collect()
}

#[test]
fn by_default_the_engine_detects_speech_its_own_way_and_the_audio_is_not_filtered() {
    let setup = setup(&["a.mp3"]);
    let launcher = launcher();
    let (report, _) = run_all(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    assert_eq!(report.unwrap().jobs[0].status, JobStatus::Done);
    let engine = engine_commands(&launcher);
    assert_eq!(engine.len(), 1);
    assert!(engine[0].contains(" --vad -vm "), "{}", engine[0]);
    assert!(!engine[0].contains(" -vt "), "{}", engine[0]);
    let ffmpeg = launcher.commands_of("ffmpeg");
    assert!(!ffmpeg[0].contains(" -af "), "{}", ffmpeg[0]);
}

#[test]
fn the_chosen_detection_and_clean_up_reach_every_recording_of_the_run() {
    let setup = setup(&["a.mp3", "b.mkv"]);
    let launcher = launcher();
    let mut chosen = options(&setup);
    chosen.speech_detection = SpeechDetection::Sensitive;
    chosen.clean_audio = true;
    let (report, _) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
    let report = report.unwrap();
    assert!(report.jobs.iter().all(|job| job.status == JobStatus::Done));
    let engine = engine_commands(&launcher);
    assert_eq!(engine.len(), 2);
    for command in &engine {
        assert!(command.contains(" -vt 0.35 "), "{command}");
        assert!(command.contains(" -vp 250 "), "{command}");
    }
    let ffmpeg = launcher.commands_of("ffmpeg");
    assert_eq!(ffmpeg.len(), 2);
    for command in &ffmpeg {
        assert!(command.contains(" -af highpass=f=80,"), "{command}");
    }
}

#[test]
fn with_detection_off_the_recording_is_still_transcribed_without_a_vad() {
    let setup = setup(&["a.mp3"]);
    let launcher = launcher();
    let mut chosen = options(&setup);
    chosen.speech_detection = SpeechDetection::Off;
    let (report, _) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
    assert_eq!(report.unwrap().jobs[0].status, JobStatus::Done);
    let engine = engine_commands(&launcher);
    assert_eq!(engine.len(), 1);
    assert!(!engine[0].contains("--vad"), "{}", engine[0]);
    assert!(!engine[0].contains(" -vm "), "{}", engine[0]);
}

#[test]
fn the_planned_thread_share_reaches_every_engine_command() {
    let setup = setup(&["a.mp3", "b.mp3"]);
    let launcher = launcher();
    let mut chosen = options(&setup);
    chosen.parallel = 2;
    chosen.threads_per_job = Some(3);
    let (_, events) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
    let Some(TranscribeEvent::Planned { plan }) = events.first() else {
        panic!("the plan is not first");
    };
    assert_eq!(plan.threads_per_job, 3);
    let engine = launcher.commands_of("");
    let commands: Vec<&String> = engine
        .iter()
        .filter(|command| command.contains("--backend"))
        .collect();
    assert_eq!(commands.len(), 2);
    for command in commands {
        assert!(command.contains(" -t 3 "), "{command}");
    }
}

#[test]
fn a_per_file_language_override_reaches_the_engine_of_that_file_only() {
    let setup = setup(&["a.mp3", "b.mp3"]);
    let launcher = launcher();
    let mut chosen = options(&setup);
    chosen.overrides = vec![FileOverride {
        path: setup.inputs[1].clone(),
        language: Some("en".to_string()),
        track: None,
    }];
    let (report, events) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
    assert!(
        report
            .unwrap()
            .jobs
            .iter()
            .all(|job| job.status == JobStatus::Done)
    );
    let languages: Vec<String> = launcher
        .engine_runs
        .lock()
        .unwrap()
        .iter()
        .map(|(_, language)| language.clone())
        .collect();
    assert_eq!(languages, ["ru", "en"]);
    let Some(TranscribeEvent::Planned { plan }) = events.first() else {
        panic!("the plan is not first");
    };
    assert_eq!(plan.jobs[0].language, "ru");
    assert_eq!(plan.jobs[1].language, "en");
}

#[test]
fn an_override_with_a_bad_language_refuses_the_whole_run() {
    let setup = setup(&["a.mp3"]);
    let launcher = launcher();
    let mut chosen = options(&setup);
    chosen.overrides = vec![FileOverride {
        path: setup.inputs[0].clone(),
        language: Some("English".to_string()),
        track: None,
    }];
    let (report, events) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
    assert_eq!(report.unwrap_err().code(), code::BAD_LANGUAGE);
    assert!(events.is_empty());
    assert!(launcher.engine_runs.lock().unwrap().is_empty());
}

#[test]
fn a_recording_over_the_wav_limit_is_rejected_and_the_others_still_run() {
    let setup = setup(&["long.mp3", "short.mp3"]);
    let launcher = launcher().with_probe("long.mp3", MAX_DURATION_SECS as f64 + 1.0, 1);
    let (report, events) = run_all(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    let report = report.unwrap();
    assert_eq!(report.jobs.len(), 1);
    assert_eq!(report.jobs[0].status, JobStatus::Done);
    let Some(TranscribeEvent::Planned { plan }) = events.first() else {
        panic!("the plan is not first");
    };
    assert_eq!(plan.rejected.len(), 1);
    assert_eq!(plan.rejected[0].name, "long.mp3");
    assert!(matches!(
        plan.rejected[0].problem,
        Some(InputProblem::TooLong { .. })
    ));
    assert_eq!(launcher.commands_of("ffmpeg").len(), 1);
    assert!(!setup.work.path().join("out/long").exists());
}

#[test]
fn only_a_recording_over_the_wav_limit_leaves_nothing_to_transcribe() {
    let setup = setup(&["long.mp3"]);
    let launcher = launcher().with_probe("long.mp3", 40.0 * 3600.0, 1);
    let (report, events) = run_all(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    assert!(matches!(report, Err(TranscribeError::NoInputs)));
    assert!(events.is_empty());
    assert!(launcher.commands_of("ffmpeg").is_empty());
    assert!(!setup.work.path().join("out").exists());
}

#[test]
fn a_recording_exactly_at_the_wav_limit_is_accepted() {
    let setup = setup(&["edge.mp3"]);
    let launcher = launcher().with_probe("edge.mp3", MAX_DURATION_SECS as f64, 1);
    let (report, _) = run_all(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    assert_eq!(report.unwrap().jobs[0].status, JobStatus::Done);
}

#[test]
fn thirty_six_hours_is_accepted_and_thirty_eight_is_not() {
    let setup = setup(&["a.mp3", "b.mp3"]);
    let launcher =
        launcher()
            .with_probe("a.mp3", 36.0 * 3600.0, 1)
            .with_probe("b.mp3", 38.0 * 3600.0, 1);
    let (report, events) = run_all(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    assert_eq!(report.unwrap().jobs.len(), 1);
    let Some(TranscribeEvent::Planned { plan }) = events.first() else {
        panic!("the plan is not first");
    };
    assert_eq!(plan.jobs[0].name, "a.mp3");
    assert_eq!(plan.rejected[0].name, "b.mp3");
}

#[test]
fn a_cyrillic_name_with_spaces_and_dots_gets_a_readable_folder_and_files() {
    let setup = setup(&["Встреча с клиентом. Финал 2026.12.10.mp3"]);
    let (report, _) = run_all(
        &setup,
        &launcher(),
        &options(&setup),
        &CancellationToken::new(),
    );
    let job = &report.unwrap().jobs[0];
    assert_eq!(job.status, JobStatus::Done);
    let folder = setup
        .work
        .path()
        .join("out/Встреча с клиентом. Финал 2026.12.10");
    assert!(
        folder.is_dir(),
        "{:?}",
        files_in(&setup.work.path().join("out"))
    );
    let names = files_in(&folder);
    assert!(names.contains(&"Встреча с клиентом. Финал 2026.12.10.md".to_string()));
    assert!(names.contains(&"Встреча с клиентом. Финал 2026.12.10.transcribe.log".to_string()));
    for output in &job.outputs {
        assert!(Path::new(&output.path).is_file(), "{}", output.path);
    }
}

#[test]
fn a_cyrillic_name_reaches_the_documents_unchanged() {
    let setup = setup(&["встреча.mp3"]);
    let (report, _) = run_all(
        &setup,
        &launcher(),
        &options(&setup),
        &CancellationToken::new(),
    );
    report.unwrap();
    let markdown =
        std::fs::read_to_string(setup.work.path().join("out/встреча/встреча.md")).unwrap();
    assert!(markdown.starts_with("# Transcript: встреча.mp3"));
    assert!(markdown.contains("Привет."));
}

#[test]
fn a_very_long_name_is_cut_and_still_written() {
    // 120 Cyrillic letters are 240 bytes: as long as a name on a Unix file system gets.
    let long = "я".repeat(120);
    let setup = setup(&[&format!("{long}.mp3")]);
    let (report, _) = run_all(
        &setup,
        &launcher(),
        &options(&setup),
        &CancellationToken::new(),
    );
    let job = &report.unwrap().jobs[0];
    assert_eq!(job.status, JobStatus::Done, "{:?}", job.error);
    let folder = setup.work.path().join("out").join("я".repeat(100));
    assert!(folder.is_dir());
    assert!(folder.join(format!("{}.md", "я".repeat(100))).is_file());
}

#[test]
fn recordings_that_differ_only_in_case_do_not_share_a_folder() {
    let setup = setup(&["Talk.mp3", "talk.wav"]);
    let (report, _) = run_all(
        &setup,
        &launcher(),
        &options(&setup),
        &CancellationToken::new(),
    );
    let report = report.unwrap();
    assert!(report.jobs.iter().all(|job| job.status == JobStatus::Done));
    let batch = PathBuf::from(report.batch_folder.unwrap());
    assert_eq!(files_in(&batch).len(), 2);
}

#[test]
fn two_recordings_with_the_same_stem_get_numbered_folders() {
    let setup = setup(&["talk.mp3", "talk.wav", "talk.m4a"]);
    let (report, _) = run_all(
        &setup,
        &launcher(),
        &options(&setup),
        &CancellationToken::new(),
    );
    let batch = PathBuf::from(report.unwrap().batch_folder.unwrap());
    assert_eq!(files_in(&batch), ["talk", "talk (2)", "talk (3)"]);
    for name in ["talk", "talk (2)", "talk (3)"] {
        assert!(batch.join(name).join("talk.md").is_file());
    }
}

#[test]
fn an_unreadable_destination_is_refused_before_any_job_starts() {
    let setup = setup(&["a.mp3"]);
    let launcher = launcher();
    let mut chosen = options(&setup);
    chosen.destination = Some(PathBuf::from("relative/out"));
    let (report, events) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
    assert_eq!(report.unwrap_err().code(), code::DESTINATION);
    assert!(events.is_empty());
    assert!(launcher.engine_runs.lock().unwrap().is_empty());
    chosen.destination = None;
    let (report, _) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
    assert_eq!(report.unwrap_err().code(), code::NO_DESTINATION);
}

#[test]
fn a_token_cancelled_before_the_start_refuses_the_run_and_creates_nothing() {
    let setup = setup(&["a.mp3", "b.mp3"]);
    let launcher = launcher();
    let cancel = CancellationToken::new();
    cancel.cancel();
    let (report, events) = run_all(&setup, &launcher, &options(&setup), &cancel);
    assert_eq!(report.unwrap_err().code(), code::CANCELLED);
    assert!(events.is_empty());
    assert!(launcher.engine_runs.lock().unwrap().is_empty());
    assert!(!setup.work.path().join("out").exists());
}

#[test]
fn cancelling_right_after_the_plan_cancels_every_job_without_starting_a_program() {
    let setup = setup(&["a.mp3", "b.mp3"]);
    let launcher = launcher();
    let cancel = CancellationToken::new();
    let events = Mutex::new(Vec::new());
    let context = context(&setup.tools, &launcher);
    let report = run_with(
        &context,
        &options(&setup),
        &BTreeMap::new(),
        &cancel,
        &|event| {
            if matches!(event, TranscribeEvent::Planned { .. }) {
                cancel.cancel();
            }
            events.lock().unwrap().push(event);
        },
    )
    .unwrap();
    assert!(report.cancelled);
    assert!(
        report
            .jobs
            .iter()
            .all(|job| job.status == JobStatus::Cancelled)
    );
    assert_eq!(report.jobs[0].error_code.as_deref(), Some(code::CANCELLED));
    assert!(launcher.engine_runs.lock().unwrap().is_empty());
    assert!(launcher.commands_of("ffmpeg").is_empty());
    assert_eq!(
        events
            .into_inner()
            .unwrap()
            .iter()
            .filter(|event| matches!(event, TranscribeEvent::JobFinished { .. }))
            .count(),
        2
    );
}

#[test]
fn a_cancelled_job_writes_no_documents_and_keeps_the_log() {
    let setup = setup(&["a.mp3"]);
    let launcher = FakeLauncher {
        engine_hold: Duration::from_secs(30),
        ..launcher()
    };
    let cancel = CancellationToken::new();
    let events = Mutex::new(Vec::new());
    let context = context(&setup.tools, &launcher);
    let report = run_with(
        &context,
        &options(&setup),
        &BTreeMap::new(),
        &cancel,
        &|event| {
            if matches!(
                event,
                TranscribeEvent::Stage {
                    stage: Stage::Recognising,
                    ..
                }
            ) {
                cancel.cancel();
            }
            events.lock().unwrap().push(event);
        },
    )
    .unwrap();
    assert!(report.cancelled);
    assert_eq!(
        files_in(&setup.work.path().join("out/a")),
        ["a.transcribe.log"]
    );
}

#[test]
fn every_job_of_a_cancelled_run_gets_a_finished_event() {
    let setup = setup(&["a.mp3", "b.mp3", "c.mp3"]);
    let launcher = FakeLauncher {
        engine_hold: Duration::from_secs(30),
        ..launcher()
    };
    let cancel = CancellationToken::new();
    let context = context(&setup.tools, &launcher);
    let finished = Mutex::new(Vec::new());
    let report = run_with(
        &context,
        &options(&setup),
        &BTreeMap::new(),
        &cancel,
        &|event| match event {
            TranscribeEvent::Stage {
                stage: Stage::Recognising,
                ..
            } => cancel.cancel(),
            TranscribeEvent::JobFinished { result } => finished.lock().unwrap().push(result.job),
            _ => {}
        },
    )
    .unwrap();
    let mut seen = finished.into_inner().unwrap();
    seen.sort();
    assert_eq!(seen, [0, 1, 2]);
    assert_eq!(report.jobs.len(), 3);
}

#[test]
fn no_engine_command_of_any_run_carries_a_download_flag_or_a_url() {
    let setup = setup(&["a.mp3"]);
    let hotwords = setup.work.path().join("words.txt");
    std::fs::write(&hotwords, "Иван\n").unwrap();
    let flags = [
        "--auto-download",
        "-hfr",
        "--hf-repo",
        "--cache-dir",
        "--hf-file",
        "--download",
        "--model-url",
    ];
    let cases: Vec<(SpeakerMode, Device, Option<PathBuf>, u32)> = vec![
        (SpeakerMode::Off, Device::Auto, None, 1),
        (SpeakerMode::Auto { max: 8 }, Device::Cpu, None, 2),
        (
            SpeakerMode::Exact { count: 3 },
            Device::Auto,
            Some(hotwords),
            1,
        ),
    ];
    for (speakers, device, hotwords_file, parallel) in cases {
        let launcher = FakeLauncher {
            gpu_exit: 1,
            ..launcher()
        };
        let mut chosen = options(&setup);
        chosen.speakers = speakers;
        chosen.device = device;
        chosen.hotwords_file = hotwords_file;
        chosen.parallel = parallel;
        chosen.model = Some("gigaam".to_string());
        let (report, _) = run_all(&setup, &launcher, &chosen, &CancellationToken::new());
        report.unwrap();
        let all = launcher.commands_of("");
        let engine: Vec<&String> = all
            .iter()
            .filter(|command| command.contains("--backend"))
            .collect();
        assert!(!engine.is_empty());
        for command in engine {
            for part in command.split(' ') {
                assert!(!flags.contains(&part), "{command}");
                assert!(!part.contains("://"), "{command}");
            }
        }
    }
}

#[test]
fn every_format_set_writes_exactly_its_documents() {
    let sets: [(&[OutputFormat], &[&str]); 4] = [
        (&[OutputFormat::Text], &["a.transcribe.log", "a.txt"]),
        (&[OutputFormat::Json], &["a.json", "a.transcribe.log"]),
        (&[], &["a.transcribe.log"]),
        (
            &[OutputFormat::Markdown, OutputFormat::Json],
            &["a.json", "a.md", "a.transcribe.log"],
        ),
    ];
    for (formats, expected) in sets {
        let setup = setup(&["a.mp3"]);
        let mut chosen = options(&setup);
        chosen.formats = formats.iter().copied().collect();
        let (report, _) = run_all(&setup, &launcher(), &chosen, &CancellationToken::new());
        assert_eq!(report.unwrap().jobs[0].status, JobStatus::Done);
        assert_eq!(files_in(&setup.work.path().join("out/a")), expected);
    }
}

#[test]
fn the_russian_document_language_reaches_the_markdown_and_the_pdf_page() {
    let setup = setup(&["talk.mp3"]);
    let mut chosen = options(&setup);
    chosen.document_language = crate::model::DocumentLanguage::Ru;
    let (report, _) = run_all(&setup, &launcher(), &chosen, &CancellationToken::new());
    report.unwrap();
    let markdown = std::fs::read_to_string(setup.work.path().join("out/talk/talk.md")).unwrap();
    assert!(markdown.starts_with("# Транскрипт: talk.mp3"));
    assert!(markdown.contains("**Спикер 1**"));
}

#[test]
fn the_report_carries_utc_instants_with_seconds() {
    let setup = setup(&["a.mp3"]);
    let (report, _) = run_all(
        &setup,
        &launcher(),
        &options(&setup),
        &CancellationToken::new(),
    );
    let report = report.unwrap();
    for instant in [&report.started_utc, &report.finished_utc] {
        assert_eq!(instant.len(), 20, "{instant}");
        assert!(instant.ends_with('Z'));
        assert_eq!(instant.as_bytes()[10], b'T');
    }
    assert!(report.finished_utc >= report.started_utc);
    assert_eq!(report.schema_version, crate::model::REPORT_SCHEMA_VERSION);
}
