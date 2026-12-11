use std::path::PathBuf;
use std::sync::Mutex;

use super::*;
use crate::context::fixtures::{Tools, context, tools};
use crate::model::{Device, SpeechDetection};
use crate::testing::FakeLauncher;

struct Setup {
    work: tempfile::TempDir,
    tools: Tools,
    input: PathBuf,
}

fn setup(models: &[&str]) -> Setup {
    let work = tempfile::tempdir().unwrap();
    let input = work.path().join("meeting.mp4");
    std::fs::write(&input, b"x").unwrap();
    Setup {
        work,
        tools: tools(models),
        input,
    }
}

fn options(setup: &Setup) -> CompareOptions {
    CompareOptions {
        input: setup.input.clone(),
        language: "ru".to_string(),
        ..CompareOptions::default()
    }
}

fn compare_in(
    setup: &Setup,
    launcher: &FakeLauncher,
    options: &CompareOptions,
    cancel: &CancellationToken,
) -> (Result<CompareReport>, Vec<CompareEvent>) {
    let events = Mutex::new(Vec::new());
    let context = context(&setup.tools, launcher);
    let report = compare_with(&context, options, &BTreeMap::new(), cancel, &|event| {
        events.lock().unwrap().push(event);
    });
    (report, events.into_inner().unwrap())
}

fn work_is_clean(setup: &Setup) -> bool {
    let work = setup.tools.dir.path().join("work");
    !work.exists() || std::fs::read_dir(work).unwrap().next().is_none()
}

#[test]
fn the_default_fragment_is_ninety_seconds_from_the_start() {
    let setup = setup(&["gigaam"]);
    let launcher = FakeLauncher::default();
    let (report, _) = compare_in(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    let report = report.unwrap();
    assert_eq!((report.start_secs, report.fragment_secs), (0, 90));
    let extraction = &launcher.commands_of("ffmpeg")[0];
    assert!(extraction.contains("-ss 0 -t 90"), "{extraction}");
    assert!(extraction.contains("-map 0:a:0"));
}

#[test]
fn the_chosen_track_is_the_one_extracted() {
    let setup = setup(&["gigaam"]);
    let launcher = FakeLauncher::default();
    let mut chosen = options(&setup);
    chosen.track = 2;
    compare_in(&setup, &launcher, &chosen, &CancellationToken::new())
        .0
        .unwrap();
    assert!(launcher.commands_of("ffmpeg")[0].contains("-map 0:a:2"));
}

#[test]
fn a_comparison_hears_the_fragment_the_way_the_run_would() {
    let setup = setup(&["gigaam"]);
    let launcher = FakeLauncher::default();
    let mut chosen = options(&setup);
    chosen.speech_detection = SpeechDetection::Strict;
    chosen.clean_audio = true;
    compare_in(&setup, &launcher, &chosen, &CancellationToken::new())
        .0
        .unwrap();
    assert!(launcher.commands_of("ffmpeg")[0].contains(" -af highpass="));
    let engines: Vec<String> = launcher
        .commands_of("")
        .into_iter()
        .filter(|command| command.contains("--backend"))
        .collect();
    assert_eq!(engines.len(), 1);
    for command in engines {
        assert!(command.contains(" -vt 0.65 "), "{command}");
        assert!(!command.contains("--diarize"), "{command}");
    }
}

#[test]
fn the_report_names_the_input_the_language_and_the_fragment() {
    let setup = setup(&["gigaam"]);
    let mut chosen = options(&setup);
    chosen.start_secs = 120;
    chosen.fragment_secs = 15;
    let (report, _) = compare_in(
        &setup,
        &FakeLauncher::default(),
        &chosen,
        &CancellationToken::new(),
    );
    let report = report.unwrap();
    assert_eq!(report.language, "ru");
    assert_eq!((report.start_secs, report.fragment_secs), (120, 15));
    assert!(report.input.ends_with("meeting.mp4"));
    assert!(!report.input.starts_with(r"\\?\"));
}

#[test]
fn named_models_run_in_the_order_given_not_the_catalog_order() {
    let setup = setup(&["gigaam", "whisper"]);
    let mut chosen = options(&setup);
    chosen.models = vec!["whisper".to_string(), "gigaam".to_string()];
    let (report, events) = compare_in(
        &setup,
        &FakeLauncher::default(),
        &chosen,
        &CancellationToken::new(),
    );
    let ids: Vec<_> = report
        .unwrap()
        .results
        .iter()
        .map(|result| result.model_id.clone())
        .collect();
    assert_eq!(ids, ["whisper", "gigaam"]);
    let started: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            CompareEvent::Started {
                index, model_id, ..
            } => Some((*index, model_id.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(started, [(0, "whisper"), (1, "gigaam")]);
}

#[test]
fn every_event_carries_its_index_and_the_total() {
    let setup = setup(&["gigaam", "whisper"]);
    let (_, events) = compare_in(
        &setup,
        &FakeLauncher::default(),
        &options(&setup),
        &CancellationToken::new(),
    );
    assert_eq!(events.len(), 4);
    for (position, event) in events.iter().enumerate() {
        let (index, total) = match event {
            CompareEvent::Started { index, total, .. }
            | CompareEvent::Finished { index, total, .. } => (*index, *total),
        };
        assert_eq!(total, 2);
        assert_eq!(index, position / 2);
    }
}

#[test]
fn a_finished_event_carries_the_same_result_the_report_does() {
    let setup = setup(&["gigaam"]);
    let (report, events) = compare_in(
        &setup,
        &FakeLauncher::default(),
        &options(&setup),
        &CancellationToken::new(),
    );
    let report = report.unwrap();
    let Some(CompareEvent::Finished { result, .. }) = events.last() else {
        panic!("no finished event");
    };
    assert_eq!(result, &report.results[0]);
}

#[test]
fn a_result_that_is_not_json_is_reported_for_that_model() {
    let setup = setup(&["gigaam", "whisper"]);
    let launcher = FakeLauncher {
        result_json: "garbage".to_string(),
        ..FakeLauncher::default()
    };
    let (report, _) = compare_in(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    let report = report.unwrap();
    assert_eq!(report.results.len(), 2);
    for result in &report.results {
        assert!(!result.ok);
        assert_eq!(result.error_code.as_deref(), Some(code::BAD_ENGINE_OUTPUT));
        assert!(result.text.is_empty());
        assert_eq!(result.speed, None);
        assert_eq!(result.segments, 0);
    }
}

#[test]
fn a_result_that_is_not_an_object_is_a_bad_engine_output() {
    for text in ["[1, 2]", "\"text\"", "7", "null"] {
        let setup = setup(&["gigaam"]);
        let launcher = FakeLauncher {
            result_json: text.to_string(),
            ..FakeLauncher::default()
        };
        let (report, _) = compare_in(
            &setup,
            &launcher,
            &options(&setup),
            &CancellationToken::new(),
        );
        let result = report.unwrap().results.remove(0);
        assert!(!result.ok, "{text}");
        assert_eq!(
            result.error_code.as_deref(),
            Some(code::BAD_ENGINE_OUTPUT),
            "{text}"
        );
    }
}

#[test]
fn a_result_without_segments_is_a_success_with_no_text() {
    for text in ["{}", r#"{"transcription": []}"#] {
        let setup = setup(&["gigaam"]);
        let launcher = FakeLauncher {
            result_json: text.to_string(),
            ..FakeLauncher::default()
        };
        let (report, _) = compare_in(
            &setup,
            &launcher,
            &options(&setup),
            &CancellationToken::new(),
        );
        let result = report.unwrap().results.remove(0);
        assert!(result.ok, "{text}");
        assert_eq!(result.segments, 0);
        assert!(result.text.is_empty());
    }
}

#[test]
fn an_extraction_failure_is_an_error_and_no_engine_starts() {
    let setup = setup(&["gigaam"]);
    let launcher = FakeLauncher {
        ffmpeg_exit: 1,
        ..FakeLauncher::default()
    };
    let (report, events) = compare_in(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    let error = report.unwrap_err();
    assert_eq!(error.code(), code::IO);
    assert!(error.to_string().contains("cannot extract audio track 0"));
    assert!(events.is_empty());
    assert!(launcher.engine_runs.lock().unwrap().is_empty());
    assert!(work_is_clean(&setup));
}

#[test]
fn a_missing_vad_model_is_refused_before_the_fragment_is_cut() {
    let setup = setup(&["gigaam"]);
    let launcher = FakeLauncher::default();
    let context = context(&setup.tools, &launcher);
    let vad_file = context
        .catalog
        .companion(CompanionRole::Vad)
        .map(|companion| context.layout.model_file(&companion.entry.source.file))
        .unwrap();
    std::fs::remove_file(&vad_file).unwrap();
    let error = compare_with(
        &context,
        &options(&setup),
        &BTreeMap::new(),
        &CancellationToken::new(),
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(error.code(), code::COMPANION_MISSING);
    assert!(launcher.commands_of("ffmpeg").is_empty());
}

#[test]
fn a_token_cancelled_before_the_start_returns_a_cancelled_empty_report() {
    let setup = setup(&["gigaam"]);
    let launcher = FakeLauncher::default();
    let cancel = CancellationToken::new();
    cancel.cancel();
    let (report, events) = compare_in(&setup, &launcher, &options(&setup), &cancel);
    let report = report.unwrap();
    assert!(report.cancelled);
    assert!(report.results.is_empty());
    assert!(events.is_empty());
    assert!(launcher.engine_runs.lock().unwrap().is_empty());
    assert!(work_is_clean(&setup));
}

#[test]
fn the_cpu_device_never_tries_the_gpu_build() {
    let setup = setup(&["gigaam"]);
    let launcher = FakeLauncher {
        gpu_exit: 1,
        ..FakeLauncher::default()
    };
    let mut chosen = options(&setup);
    chosen.device = Device::Cpu;
    let (report, _) = compare_in(&setup, &launcher, &chosen, &CancellationToken::new());
    assert!(report.unwrap().results[0].ok);
    let runs = launcher.engine_runs.lock().unwrap();
    assert!(runs.iter().all(|(gpu, _)| !gpu));
}

#[test]
fn a_failing_gpu_build_is_repeated_on_the_cpu_and_still_succeeds() {
    let setup = setup(&["gigaam"]);
    let launcher = FakeLauncher {
        gpu_exit: 1,
        ..FakeLauncher::default()
    };
    let (report, _) = compare_in(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    );
    assert!(report.unwrap().results[0].ok);
    assert_eq!(launcher.engine_runs.lock().unwrap().len(), 2);
}

#[test]
fn every_model_reads_the_language_asked_for() {
    let setup = setup(&["gigaam", "whisper"]);
    let launcher = FakeLauncher::default();
    compare_in(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    )
    .0
    .unwrap();
    let runs = launcher.engine_runs.lock().unwrap();
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|(_, language)| language == "ru"));
}

#[test]
fn a_comparison_command_never_downloads_and_never_separates_speakers() {
    let setup = setup(&["gigaam", "whisper"]);
    let launcher = FakeLauncher::default();
    compare_in(
        &setup,
        &launcher,
        &options(&setup),
        &CancellationToken::new(),
    )
    .0
    .unwrap();
    let all = launcher.commands_of("");
    let engine: Vec<&String> = all
        .iter()
        .filter(|command| command.contains("--backend"))
        .collect();
    assert_eq!(engine.len(), 2);
    for command in engine {
        for part in command.split(' ') {
            assert!(
                !["--auto-download", "-hfr", "--hf-repo", "--cache-dir"].contains(&part),
                "{command}"
            );
            assert!(!part.starts_with("--diarize"), "{command}");
        }
    }
}

#[test]
fn an_installed_model_for_another_language_is_not_compared() {
    let setup = setup(&["gigaam", "cohere"]);
    let (report, _) = compare_in(
        &setup,
        &FakeLauncher::default(),
        &options(&setup),
        &CancellationToken::new(),
    );
    let ids: Vec<_> = report
        .unwrap()
        .results
        .iter()
        .map(|result| result.model_id.clone())
        .collect();
    assert!(!ids.contains(&"cohere".to_string()));
    assert!(ids.contains(&"gigaam".to_string()));
}

#[test]
fn a_directory_given_as_the_input_is_refused() {
    let setup = setup(&["gigaam"]);
    let mut chosen = options(&setup);
    chosen.input = setup.work.path().to_path_buf();
    let (report, _) = compare_in(
        &setup,
        &FakeLauncher::default(),
        &chosen,
        &CancellationToken::new(),
    );
    assert_eq!(report.unwrap_err().code(), code::NO_INPUTS);
}

#[test]
fn a_source_with_a_cyrillic_name_and_spaces_is_compared() {
    let setup = setup(&["gigaam"]);
    let renamed = setup.work.path().join("запись разговора 1.mp4");
    std::fs::rename(&setup.input, &renamed).unwrap();
    let mut chosen = options(&setup);
    chosen.input = renamed;
    let launcher = FakeLauncher::default();
    let (report, _) = compare_in(&setup, &launcher, &chosen, &CancellationToken::new());
    assert!(report.unwrap().results[0].ok);
    assert!(launcher.commands_of("ffmpeg")[0].contains("запись разговора 1.mp4"));
}
