use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::*;
use crate::code;
use crate::context::fixtures::{Tools, context, tools};
use crate::model::{Device, OutputFormat, OutputKind, ProcessKind, Stage};
use crate::testing::FakeLauncher;
use crate::warning;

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

fn run_events(
    setup: &Setup,
    launcher: &FakeLauncher,
    options: &TranscribeOptions,
    cancel: &CancellationToken,
    watch: &(dyn Fn(&TranscribeEvent) + Sync),
) -> (Result<TranscribeReport>, Vec<TranscribeEvent>) {
    let events = Mutex::new(Vec::new());
    let context = context(&setup.tools, launcher);
    let report = run_with(&context, options, &BTreeMap::new(), cancel, &|event| {
        watch(&event);
        events.lock().unwrap().push(event);
    });
    (report, events.into_inner().unwrap())
}

fn stage_names(events: &[TranscribeEvent], job: usize) -> Vec<Stage> {
    events
        .iter()
        .filter_map(|event| match event {
            TranscribeEvent::Stage { job: at, stage, .. } if *at == job => Some(*stage),
            _ => None,
        })
        .collect()
}

fn files_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn work_is_clean(setup: &Setup) -> bool {
    let work = setup.tools.dir.path().join("work");
    !work.exists() || std::fs::read_dir(work).unwrap().next().is_none()
}

#[test]
fn one_recording_walks_the_stages_and_writes_every_document() {
    let setup = setup(&["talk.mp3"]);
    let launcher = launcher();
    let (report, events) = run_events(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
        &|_| {},
    );
    let report = report.unwrap();
    assert!(!report.cancelled);
    assert_eq!(report.jobs.len(), 1);
    let job = &report.jobs[0];
    assert_eq!(job.status, JobStatus::Done);
    assert_eq!(job.device_used, Some(Device::Auto));
    assert_eq!(job.segments, 2);
    assert_eq!(job.speakers, Some(2));
    assert_eq!(job.duration_secs, Some(10.0));
    assert!(job.warnings.is_empty());

    let folder = setup.work.path().join("out").join("talk");
    assert_eq!(
        files_in(&folder),
        [
            "talk.json",
            "talk.md",
            "talk.pdf",
            "talk.transcribe.log",
            "talk.txt"
        ]
    );
    let kinds: Vec<_> = job.outputs.iter().map(|output| output.kind).collect();
    assert_eq!(
        kinds,
        [
            OutputKind::Markdown,
            OutputKind::Text,
            OutputKind::Json,
            OutputKind::Pdf,
            OutputKind::Log
        ]
    );
    assert!(work_is_clean(&setup));

    let stages = stage_names(&events, 0);
    assert_eq!(stages.first(), Some(&Stage::ExtractingAudio));
    for stage in [
        Stage::LoadingModel,
        Stage::DetectingSpeech,
        Stage::SeparatingSpeakers,
        Stage::Recognising,
        Stage::WritingDocuments,
        Stage::PrintingPdf,
    ] {
        assert!(stages.contains(&stage), "{stage:?}");
    }
    let order: Vec<usize> = [
        Stage::ExtractingAudio,
        Stage::LoadingModel,
        Stage::DetectingSpeech,
        Stage::WritingDocuments,
        Stage::PrintingPdf,
    ]
    .iter()
    .map(|stage| stages.iter().position(|seen| seen == stage).unwrap())
    .collect();
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]));

    assert!(matches!(
        events.first(),
        Some(TranscribeEvent::Planned { .. })
    ));
    assert!(
        matches!(events.last(), Some(TranscribeEvent::Overall { overall }) if overall.done_percent == 100.0)
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, TranscribeEvent::Progress { .. }))
    );
    assert!(events.iter().any(|event| matches!(
        event,
        TranscribeEvent::Log { message, .. } if message.contains("Привет")
    )));
}

#[test]
fn stage_events_name_the_working_process() {
    let setup = setup(&["talk.mp3"]);
    let (_, events) = run_events(
        &setup,
        &launcher(),
        &options(&setup),
        &CancellationToken::new(),
        &|_| {},
    );
    let process_of = |wanted: Stage| {
        events.iter().find_map(|event| match event {
            TranscribeEvent::Stage {
                stage,
                pid,
                process,
                ..
            } if *stage == wanted => Some((*pid, *process)),
            _ => None,
        })
    };
    assert_eq!(
        process_of(Stage::ExtractingAudio),
        Some((Some(8001), Some(ProcessKind::Ffmpeg)))
    );
    assert_eq!(
        process_of(Stage::LoadingModel),
        Some((Some(9001), Some(ProcessKind::Engine)))
    );
    assert_eq!(
        process_of(Stage::PrintingPdf),
        Some((Some(7001), Some(ProcessKind::Browser)))
    );
    assert_eq!(process_of(Stage::WritingDocuments), Some((None, None)));
}

#[test]
fn two_at_a_time_over_three_recordings() {
    let setup = setup(&["a.mp3", "b.mp3", "c.mp3"]);
    let launcher = FakeLauncher {
        engine_hold: Duration::from_millis(120),
        ..launcher()
    };
    let mut chosen = options(&setup);
    chosen.parallel = 2;
    let (report, events) = run_events(
        &setup,
        &launcher,
        &chosen,
        &CancellationToken::new(),
        &|_| {},
    );
    let report = report.unwrap();

    assert_eq!(launcher.max_running.load(Ordering::SeqCst), 2);
    assert!(report.jobs.iter().all(|job| job.status == JobStatus::Done));
    let batch = PathBuf::from(report.batch_folder.clone().unwrap());
    assert!(batch.starts_with(setup.work.path().join("out")));
    assert_eq!(files_in(&batch), ["a", "b", "c"]);
    for name in ["a", "b", "c"] {
        assert!(batch.join(name).join(format!("{name}.md")).is_file());
    }
    let order: Vec<usize> = report.jobs.iter().map(|job| job.job).collect();
    assert_eq!(order, [0, 1, 2]);

    let started: Vec<usize> = events
        .iter()
        .filter_map(|event| match event {
            TranscribeEvent::Stage {
                job,
                stage: Stage::ExtractingAudio,
                ..
            } => Some(*job),
            _ => None,
        })
        .collect();
    assert_eq!(started.len(), 3);
    assert_eq!(started[2], 2);
    let finished = events
        .iter()
        .filter(|event| matches!(event, TranscribeEvent::JobFinished { .. }))
        .count();
    assert_eq!(finished, 3);
    assert!(work_is_clean(&setup));
}

#[test]
fn a_failing_gpu_is_repeated_on_the_cpu_build() {
    let setup = setup(&["talk.mp3"]);
    let launcher = FakeLauncher {
        gpu_exit: 3,
        ..launcher()
    };
    let (report, events) = run_events(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
        &|_| {},
    );
    let job = &report.unwrap().jobs[0];
    assert_eq!(job.status, JobStatus::Done);
    assert_eq!(job.device_used, Some(Device::Cpu));
    assert_eq!(job.warnings, [warning::GPU_FAILED_RETRIED_ON_CPU]);
    assert!(stage_names(&events, 0).contains(&Stage::RetryingOnCpu));
    let runs = launcher.engine_runs.lock().unwrap().clone();
    assert_eq!(
        runs.iter().map(|(gpu, _)| *gpu).collect::<Vec<_>>(),
        [true, false]
    );

    let log =
        std::fs::read_to_string(setup.work.path().join("out/talk/talk.transcribe.log")).unwrap();
    assert_eq!(log.matches("--backend").count(), 2);
}

#[test]
fn the_cpu_device_never_tries_the_gpu_build() {
    let setup = setup(&["talk.mp3"]);
    let launcher = FakeLauncher {
        gpu_exit: 3,
        ..launcher()
    };
    let mut chosen = options(&setup);
    chosen.device = Device::Cpu;
    let (report, _) = run_events(
        &setup,
        &launcher,
        &chosen,
        &CancellationToken::new(),
        &|_| {},
    );
    let job = &report.unwrap().jobs[0];
    assert_eq!(job.status, JobStatus::Done);
    assert_eq!(
        launcher
            .engine_runs
            .lock()
            .unwrap()
            .iter()
            .map(|(gpu, _)| *gpu)
            .collect::<Vec<_>>(),
        [false]
    );
}

#[test]
fn both_builds_failing_fails_the_job_and_keeps_its_log() {
    let setup = setup(&["a.mp3", "b.mp3"]);
    let launcher = FakeLauncher {
        gpu_exit: 1,
        cpu_exit: 2,
        ..launcher()
    };
    let (report, _) = run_events(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
        &|_| {},
    );
    let report = report.unwrap();
    assert_eq!(report.jobs.len(), 2);
    for job in &report.jobs {
        assert_eq!(job.status, JobStatus::Failed);
        assert_eq!(job.error_code.as_deref(), Some(code::ENGINE_FAILED));
        assert!(
            job.outputs
                .iter()
                .all(|output| output.kind == OutputKind::Log)
        );
        assert!(job.error.as_deref().unwrap().contains("code 2"));
    }
    assert!(work_is_clean(&setup));
}

#[test]
fn without_a_cpu_build_a_gpu_failure_is_final_and_says_so() {
    let setup = setup(&["talk.mp3"]);
    std::fs::remove_dir_all(setup.tools.dir.path().join("crispasr-cpu")).unwrap();
    let launcher = FakeLauncher {
        gpu_exit: 1,
        ..launcher()
    };
    let (report, _) = run_events(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
        &|_| {},
    );
    let job = &report.unwrap().jobs[0];
    if crate::testing::cpu_shares_gpu_executable() {
        assert_eq!(job.status, JobStatus::Done);
        assert_eq!(job.warnings, [warning::GPU_FAILED_RETRIED_ON_CPU]);
        return;
    }
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(job.error_code.as_deref(), Some(code::ENGINE_FAILED));
    assert_eq!(job.warnings, [warning::NO_CPU_BUILD]);
}

#[test]
fn an_extraction_failure_fails_only_with_its_own_code() {
    let setup = setup(&["talk.mp3"]);
    let launcher = FakeLauncher {
        ffmpeg_exit: 1,
        ..launcher()
    };
    let (report, _) = run_events(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
        &|_| {},
    );
    let job = &report.unwrap().jobs[0];
    assert_eq!(job.error_code.as_deref(), Some(code::EXTRACT_FAILED));
    assert!(launcher.engine_runs.lock().unwrap().is_empty());
}

#[test]
fn cancelling_mid_run_kills_the_engine_and_cancels_what_is_left() {
    let setup = setup(&["a.mp3", "b.mp3", "c.mp3"]);
    let launcher = FakeLauncher {
        engine_hold: Duration::from_secs(30),
        ..launcher()
    };
    let cancel = CancellationToken::new();
    let began = std::time::Instant::now();
    let (report, _) = run_events(&setup, &launcher, &options(&setup), &cancel, &|event| {
        if matches!(
            event,
            TranscribeEvent::Stage {
                stage: Stage::Recognising,
                ..
            }
        ) {
            cancel.cancel();
        }
    });
    let report = report.unwrap();
    assert!(began.elapsed() < Duration::from_secs(10));
    assert!(report.cancelled);
    assert!(
        report
            .jobs
            .iter()
            .all(|job| job.status == JobStatus::Cancelled)
    );
    assert_eq!(launcher.engine_runs.lock().unwrap().len(), 1);
    assert!(work_is_clean(&setup));
}

#[test]
fn a_pdf_problem_is_a_warning_and_never_a_failure() {
    let setup = setup(&["talk.mp3"]);
    let launcher = FakeLauncher {
        browser_exit: 1,
        ..launcher()
    };
    let (report, _) = run_events(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
        &|_| {},
    );
    let job = &report.unwrap().jobs[0];
    assert_eq!(job.status, JobStatus::Done);
    assert_eq!(job.warnings, [warning::PDF_FAILED]);
    assert!(
        job.outputs
            .iter()
            .all(|output| output.kind != OutputKind::Pdf)
    );
    assert!(setup.work.path().join("out/talk/talk.md").is_file());
    assert!(!setup.work.path().join("out/talk/talk.pdf").exists());
}

#[test]
fn no_browser_is_a_warning_too() {
    let setup = setup(&["talk.mp3"]);
    let launcher = launcher();
    let mut context = context(&setup.tools, &launcher);
    context.host.browser = None;
    let report = run_with(
        &context,
        &options(&setup),
        &BTreeMap::new(),
        &CancellationToken::new(),
        &|_| {},
    )
    .unwrap();
    assert_eq!(report.jobs[0].status, JobStatus::Done);
    assert_eq!(report.jobs[0].warnings, [warning::PDF_NO_BROWSER]);
}

#[test]
fn only_the_requested_formats_are_written_and_the_log_always_is() {
    let setup = setup(&["talk.mp3"]);
    let mut chosen = options(&setup);
    chosen.formats = [OutputFormat::Markdown].into_iter().collect();
    let (report, _) = run_events(
        &setup,
        &launcher(),
        &chosen,
        &CancellationToken::new(),
        &|_| {},
    );
    assert_eq!(report.unwrap().jobs[0].status, JobStatus::Done);
    assert_eq!(
        files_in(&setup.work.path().join("out/talk")),
        ["talk.md", "talk.transcribe.log"]
    );
}

#[test]
fn hotwords_are_ignored_with_a_warning_for_a_model_that_cannot_take_them() {
    let setup = setup(&["talk.mp3"]);
    let words = setup.work.path().join("words.txt");
    std::fs::write(&words, "Иванов").unwrap();
    let mut chosen = options(&setup);
    chosen.hotwords_file = Some(words);
    let launcher = launcher();
    let (report, _) = run_events(
        &setup,
        &launcher,
        &chosen,
        &CancellationToken::new(),
        &|_| {},
    );
    let job = &report.unwrap().jobs[0];
    assert_eq!(job.warnings, [warning::HOTWORDS_IGNORED]);
    assert!(
        launcher
            .commands_of("")
            .iter()
            .all(|command| !command.contains("--hotwords-file"))
    );
}

#[test]
fn hotwords_reach_a_model_that_takes_them() {
    let setup = setup(&["talk.mp3"]);
    let words = setup.work.path().join("words.txt");
    std::fs::write(&words, "Smith").unwrap();
    let mut chosen = options(&setup);
    chosen.language = "en".to_string();
    chosen.hotwords_file = Some(words);
    let launcher = launcher();
    let (report, _) = run_events(
        &setup,
        &launcher,
        &chosen,
        &CancellationToken::new(),
        &|_| {},
    );
    assert!(report.unwrap().jobs[0].warnings.is_empty());
    let engine: Vec<String> = launcher
        .commands_of("")
        .into_iter()
        .filter(|command| command.contains("--backend"))
        .collect();
    assert_eq!(engine.len(), 1);
    assert!(engine[0].contains("--backend cohere_v2"));
    assert!(engine[0].contains("--hotwords-file"));
}

#[test]
fn the_engine_command_never_downloads_and_the_log_starts_with_it() {
    let setup = setup(&["talk.mp3"]);
    let launcher = launcher();
    let (report, _) = run_events(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
        &|_| {},
    );
    report.unwrap();
    for command in launcher.commands_of("") {
        for forbidden in ["--auto-download", "-hfr", "--hf-repo", "--cache-dir"] {
            assert!(!command.split(' ').any(|part| part == forbidden));
        }
    }
    let log =
        std::fs::read_to_string(setup.work.path().join("out/talk/talk.transcribe.log")).unwrap();
    let first_engine_line = log.lines().find(|line| line.contains("--backend")).unwrap();
    assert!(first_engine_line.contains("-ojf"));
    assert!(log.contains("crispasr: progress = 50%"));
}

#[test]
fn a_run_with_nothing_to_transcribe_is_refused() {
    let setup = setup(&[]);
    let mut chosen = options(&setup);
    chosen.inputs = vec![setup.work.path().join("missing.mp3")];
    let (report, events) = run_events(
        &setup,
        &launcher(),
        &chosen,
        &CancellationToken::new(),
        &|_| {},
    );
    assert!(matches!(report, Err(TranscribeError::NoInputs)));
    assert!(events.is_empty());
}

#[test]
fn sources_are_untouched() {
    let setup = setup(&["talk.mp3"]);
    let before = std::fs::read(&setup.inputs[0]).unwrap();
    let (report, _) = run_events(
        &setup,
        &launcher(),
        &options(&setup),
        &CancellationToken::new(),
        &|_| {},
    );
    report.unwrap();
    assert_eq!(std::fs::read(&setup.inputs[0]).unwrap(), before);
    assert_eq!(files_in(setup.work.path()), ["out", "talk.mp3"]);
}

#[test]
fn a_second_run_into_the_same_destination_does_not_overwrite_the_first() {
    let setup = setup(&["talk.mp3"]);
    for _ in 0..2 {
        let (report, _) = run_events(
            &setup,
            &launcher(),
            &options(&setup),
            &CancellationToken::new(),
            &|_| {},
        );
        report.unwrap();
    }
    assert_eq!(
        files_in(&setup.work.path().join("out")),
        ["talk", "talk (2)"]
    );
}

#[test]
fn the_json_carries_the_engines_result_and_the_run_block() {
    let setup = setup(&["talk.mp3"]);
    let (report, _) = run_events(
        &setup,
        &launcher(),
        &options(&setup),
        &CancellationToken::new(),
        &|_| {},
    );
    report.unwrap();
    let text = std::fs::read_to_string(setup.work.path().join("out/talk/talk.json")).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["crispasr"]["backend"], "gigaam");
    assert_eq!(value["transcribe"]["file_name"], "talk.mp3");
    assert_eq!(value["transcribe"]["language"], "ru");
    assert_eq!(value["transcribe"]["model_id"], "gigaam");
    assert!(
        value["transcribe"]["finished_utc"]
            .as_str()
            .unwrap()
            .ends_with('Z')
    );
    assert_eq!(value["transcription"].as_array().unwrap().len(), 2);
}
