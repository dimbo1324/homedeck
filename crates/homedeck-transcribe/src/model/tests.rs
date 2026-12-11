use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::*;

fn keys(value: &Value) -> Vec<String> {
    let mut names: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
    names.sort();
    names
}

fn expect(names: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    names.sort();
    names
}

fn round_trip<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(value: &T) {
    let text = serde_json::to_string(value).unwrap();
    let back: T = serde_json::from_str(&text).unwrap();
    assert_eq!(&back, value);
}

fn written<T: Serialize>(value: T) -> Value {
    serde_json::to_value(value).unwrap()
}

fn job_result() -> JobResult {
    JobResult {
        job: 2,
        status: JobStatus::Failed,
        outputs: vec![OutputFile {
            kind: OutputKind::Log,
            path: "/out/a.transcribe.log".to_string(),
        }],
        error_code: Some("engine_failed".to_string()),
        error: Some("boom".to_string()),
        warnings: vec!["pdf_failed".to_string()],
        device_used: Some(Device::Cpu),
        elapsed_secs: 1.5,
        duration_secs: Some(10.0),
        speakers: Some(2),
        segments: 3,
    }
}

fn discovered(problem: Option<InputProblem>) -> DiscoveredInput {
    DiscoveredInput {
        path: "/in/a.mp3".to_string(),
        name: "a.mp3".to_string(),
        size_bytes: 7,
        duration_secs: Some(1.0),
        audio_tracks: Some(1),
        problem,
    }
}

fn plan() -> RunPlan {
    RunPlan {
        batch_folder: Some("/out/batch".to_string()),
        jobs: vec![JobPlan {
            job: 0,
            source: "/in/a.mp3".to_string(),
            name: "a.mp3".to_string(),
            output_folder: "/out/batch/a".to_string(),
            size_bytes: 7,
            duration_secs: None,
            language: "ru".to_string(),
            track: 0,
            model_id: "gigaam".to_string(),
            model_title: "GigaAM".to_string(),
        }],
        rejected: vec![discovered(Some(InputProblem::Link))],
        forecast: MemoryForecast {
            needed_bytes: 1,
            available_bytes: None,
            total_bytes: Some(2),
            fits: true,
        },
        threads_per_job: 4,
        warnings: vec!["low_memory".to_string()],
    }
}

#[test]
fn options_use_the_field_names_the_interface_sends() {
    let value = written(TranscribeOptions::default());
    assert_eq!(
        keys(&value),
        expect(&[
            "inputs",
            "recursive",
            "language",
            "overrides",
            "model",
            "speakers",
            "track",
            "hotwords_file",
            "speech_detection",
            "clean_audio",
            "device",
            "formats",
            "document_language",
            "destination",
            "parallel",
            "threads_per_job",
            "tools_dir",
        ])
    );
}

#[test]
fn options_defaults_are_what_a_fresh_screen_shows() {
    let options = TranscribeOptions::default();
    assert!(options.recursive);
    assert_eq!(options.parallel, 1);
    assert_eq!(options.device, Device::Auto);
    assert_eq!(options.document_language, DocumentLanguage::En);
    assert_eq!(
        options.speakers,
        SpeakerMode::Auto {
            max: DEFAULT_MAX_SPEAKERS
        }
    );
    assert_eq!(options.formats.len(), OutputFormat::ALL.len());
    assert_eq!(options.track, 0);
}

#[test]
fn an_empty_object_deserialises_to_the_defaults() {
    let options: TranscribeOptions = serde_json::from_value(json!({})).unwrap();
    assert_eq!(options, TranscribeOptions::default());
    let settings: TranscribeSettings = serde_json::from_value(json!({})).unwrap();
    assert_eq!(settings, TranscribeSettings::default());
    let compare: CompareOptions = serde_json::from_value(json!({})).unwrap();
    assert_eq!(compare, CompareOptions::default());
}

#[test]
fn an_interface_payload_becomes_options() {
    let options: TranscribeOptions = serde_json::from_value(json!({
        "inputs": ["/in/a.mp3"],
        "recursive": false,
        "language": "en",
        "overrides": [{"path": "/in/a.mp3", "language": "ru", "track": 1}],
        "model": "gigaam",
        "speakers": {"mode": "exact", "count": 3},
        "track": 2,
        "hotwords_file": "/w.txt",
        "device": "cpu",
        "formats": ["markdown", "pdf"],
        "document_language": "ru",
        "destination": "/out",
        "parallel": 4,
        "threads_per_job": 2,
        "tools_dir": "/tools"
    }))
    .unwrap();
    assert_eq!(options.inputs, [PathBuf::from("/in/a.mp3")]);
    assert!(!options.recursive);
    assert_eq!(options.overrides[0].language.as_deref(), Some("ru"));
    assert_eq!(options.overrides[0].track, Some(1));
    assert_eq!(options.speakers, SpeakerMode::Exact { count: 3 });
    assert_eq!(options.device, Device::Cpu);
    assert_eq!(
        options.formats,
        BTreeSet::from([OutputFormat::Markdown, OutputFormat::Pdf])
    );
    assert_eq!(options.document_language, DocumentLanguage::Ru);
    assert_eq!(options.parallel, 4);
    assert_eq!(options.threads_per_job, Some(2));
    round_trip(&options);
}

#[test]
fn speaker_modes_are_tagged_by_mode() {
    assert_eq!(
        written(SpeakerMode::Auto { max: 8 }),
        json!({"mode": "auto", "max": 8})
    );
    assert_eq!(
        written(SpeakerMode::Exact { count: 2 }),
        json!({"mode": "exact", "count": 2})
    );
    assert_eq!(written(SpeakerMode::Off), json!({"mode": "off"}));
    assert!(serde_json::from_value::<SpeakerMode>(json!({"mode": "many"})).is_err());
}

#[test]
fn simple_enums_serialise_in_snake_case() {
    assert_eq!(written(OutputFormat::Markdown), json!("markdown"));
    assert_eq!(written(OutputFormat::Text), json!("text"));
    assert_eq!(written(DocumentLanguage::Ru), json!("ru"));
    assert_eq!(written(Device::Cpu), json!("cpu"));
    assert_eq!(written(Device::Auto), json!("auto"));
    assert_eq!(written(ProcessKind::Ffmpeg), json!("ffmpeg"));
    assert_eq!(written(LogLevel::Warning), json!("warning"));
    assert_eq!(written(JobStatus::Cancelled), json!("cancelled"));
    assert_eq!(written(OutputKind::Log), json!("log"));
    assert_eq!(written(CatalogLayer::BuiltIn), json!("built_in"));
    assert_eq!(written(EngineBuild::Gpu), json!("gpu"));
    assert_eq!(
        written(CompanionRole::SpeakerEmbedder),
        json!("speaker_embedder")
    );
    assert_eq!(written(ToolsDirSource::HomedeckEnv), json!("homedeck_env"));
    assert_eq!(written(ToolsDirSource::LegacyEnv), json!("legacy_env"));
}

#[test]
fn every_stage_has_the_name_the_interface_switches_on() {
    let stages = [
        (Stage::Queued, "queued"),
        (Stage::ExtractingAudio, "extracting_audio"),
        (Stage::LoadingModel, "loading_model"),
        (Stage::DetectingSpeech, "detecting_speech"),
        (Stage::Recognising, "recognising"),
        (Stage::SeparatingSpeakers, "separating_speakers"),
        (Stage::RetryingOnCpu, "retrying_on_cpu"),
        (Stage::WritingDocuments, "writing_documents"),
        (Stage::PrintingPdf, "printing_pdf"),
        (Stage::Done, "done"),
        (Stage::Failed, "failed"),
        (Stage::Skipped, "skipped"),
        (Stage::Cancelled, "cancelled"),
    ];
    for (stage, name) in stages {
        assert_eq!(written(stage), json!(name));
        assert_eq!(serde_json::from_value::<Stage>(json!(name)).unwrap(), stage);
    }
}

#[test]
fn settings_use_the_field_names_the_interface_reads() {
    let value = written(TranscribeSettings::default());
    assert_eq!(
        keys(&value),
        expect(&[
            "schema_version",
            "tools_dir",
            "language",
            "model_preferences",
            "speakers",
            "speech_detection",
            "clean_audio",
            "device",
            "formats",
            "recursive",
            "parallel",
            "threads_per_job",
            "destination",
        ])
    );
    assert_eq!(value["schema_version"], json!(SETTINGS_SCHEMA_VERSION));
    assert_eq!(value["language"], json!("ru"));
}

#[test]
fn settings_round_trip_with_preferences() {
    let settings = TranscribeSettings {
        model_preferences: BTreeMap::from([("ru".to_string(), "gigaam".to_string())]),
        destination: Some(PathBuf::from("/out")),
        formats: BTreeSet::from([OutputFormat::Json]),
        ..TranscribeSettings::default()
    };
    round_trip(&settings);
}

#[test]
fn an_unknown_settings_field_from_a_newer_version_is_ignored() {
    let settings: TranscribeSettings =
        serde_json::from_value(json!({"language": "de", "from_the_future": 1})).unwrap();
    assert_eq!(settings.language, "de");
}

#[test]
fn input_problems_are_tagged_by_code() {
    let cases = [
        (InputProblem::NotFound, json!({"code": "not_found"})),
        (InputProblem::Link, json!({"code": "link"})),
        (
            InputProblem::UnsupportedExtension,
            json!({"code": "unsupported_extension"}),
        ),
        (InputProblem::NotMedia, json!({"code": "not_media"})),
        (
            InputProblem::NoAudio { track: 3 },
            json!({"code": "no_audio", "track": 3}),
        ),
        (
            InputProblem::TooLong {
                duration_secs: 200_000.5,
                max_secs: MAX_DURATION_SECS,
            },
            json!({"code": "too_long", "duration_secs": 200_000.5, "max_secs": MAX_DURATION_SECS}),
        ),
        (
            InputProblem::Unreadable {
                reason: "x".to_string(),
            },
            json!({"code": "unreadable", "reason": "x"}),
        ),
    ];
    for (problem, expected) in cases {
        assert_eq!(written(&problem), expected);
        round_trip(&problem);
    }
}

#[test]
fn the_wav_limit_is_about_thirty_seven_hours() {
    let hours = MAX_DURATION_SECS as f64 / 3600.0;
    assert!((37.0..38.0).contains(&hours), "{hours}");
    assert!(MAX_DURATION_SECS * 32_000 + 44 <= u64::from(u32::MAX));
    assert!((MAX_DURATION_SECS + 1) * 32_000 + 44 > u64::from(u32::MAX));
}

#[test]
fn media_extensions_are_lowercase_without_a_dot() {
    for extension in MEDIA_EXTENSIONS {
        assert_eq!(extension, extension.to_ascii_lowercase());
        assert!(!extension.starts_with('.'));
    }
    assert_eq!(MAX_PARALLEL, 10);
}

#[test]
fn discovery_and_plan_use_the_interface_field_names() {
    let input = written(discovered(None));
    assert_eq!(
        keys(&input),
        expect(&[
            "path",
            "name",
            "size_bytes",
            "duration_secs",
            "audio_tracks",
            "problem"
        ])
    );
    assert_eq!(input["problem"], Value::Null);

    let discovery = Discovery {
        inputs: vec![discovered(None)],
        searched_folders: vec!["/in".to_string()],
    };
    assert_eq!(
        keys(&written(&discovery)),
        expect(&["inputs", "searched_folders"])
    );

    let value = written(plan());
    assert_eq!(
        keys(&value),
        expect(&[
            "batch_folder",
            "jobs",
            "rejected",
            "forecast",
            "threads_per_job",
            "warnings"
        ])
    );
    assert_eq!(
        keys(&value["jobs"][0]),
        expect(&[
            "job",
            "source",
            "name",
            "output_folder",
            "size_bytes",
            "duration_secs",
            "language",
            "track",
            "model_id",
            "model_title"
        ])
    );
    assert_eq!(
        keys(&value["forecast"]),
        expect(&["needed_bytes", "available_bytes", "total_bytes", "fits"])
    );
    round_trip(&plan());
    round_trip(&discovery);
}

#[test]
fn job_results_and_reports_use_the_interface_field_names() {
    let value = written(job_result());
    assert_eq!(
        keys(&value),
        expect(&[
            "job",
            "status",
            "outputs",
            "error_code",
            "error",
            "warnings",
            "device_used",
            "elapsed_secs",
            "duration_secs",
            "speakers",
            "segments"
        ])
    );
    assert_eq!(
        value["outputs"][0],
        json!({"kind": "log", "path": "/out/a.transcribe.log"})
    );

    let report = TranscribeReport {
        schema_version: REPORT_SCHEMA_VERSION,
        started_utc: "2026-12-10T00:00:00Z".to_string(),
        finished_utc: "2026-12-10T00:01:00Z".to_string(),
        batch_folder: None,
        jobs: vec![job_result()],
        cancelled: false,
    };
    assert_eq!(
        keys(&written(&report)),
        expect(&[
            "schema_version",
            "started_utc",
            "finished_utc",
            "batch_folder",
            "jobs",
            "cancelled"
        ])
    );
    round_trip(&report);
}

#[test]
fn every_event_is_tagged_by_kind_with_the_fields_the_console_reads() {
    let planned = written(TranscribeEvent::Planned { plan: plan() });
    assert_eq!(planned["kind"], json!("planned"));
    assert_eq!(keys(&planned), expect(&["kind", "plan"]));

    let stage = written(TranscribeEvent::Stage {
        job: 1,
        stage: Stage::Recognising,
        pid: Some(9),
        process: Some(ProcessKind::Engine),
    });
    assert_eq!(
        stage,
        json!({"kind": "stage", "job": 1, "stage": "recognising", "pid": 9, "process": "engine"})
    );

    let progress = written(TranscribeEvent::Progress {
        job: 0,
        percent: 12.5,
        processed_secs: None,
    });
    assert_eq!(
        progress,
        json!({"kind": "progress", "job": 0, "percent": 12.5, "processed_secs": null})
    );

    let log = written(TranscribeEvent::Log {
        job: None,
        level: LogLevel::Error,
        at_unix_ms: 5,
        message: "m".to_string(),
    });
    assert_eq!(
        log,
        json!({"kind": "log", "job": null, "level": "error", "at_unix_ms": 5, "message": "m"})
    );

    let finished = written(TranscribeEvent::JobFinished {
        result: job_result(),
    });
    assert_eq!(finished["kind"], json!("job_finished"));
    assert_eq!(finished["result"]["job"], json!(2));

    let overall = TranscribeEvent::Overall {
        overall: Overall {
            done_percent: 50.0,
            elapsed_secs: 3,
            eta_secs: None,
            jobs_total: 2,
            jobs_done: 1,
            jobs_failed: 0,
            jobs_running: 1,
        },
    };
    let value = written(&overall);
    assert_eq!(value["kind"], json!("overall"));
    assert_eq!(
        keys(&value["overall"]),
        expect(&[
            "done_percent",
            "elapsed_secs",
            "eta_secs",
            "jobs_total",
            "jobs_done",
            "jobs_failed",
            "jobs_running"
        ])
    );
    round_trip(&overall);
}

fn model_status() -> ModelStatus {
    ModelStatus {
        id: "gigaam".to_string(),
        title: "GigaAM".to_string(),
        layer: CatalogLayer::Local,
        file: "g.gguf".to_string(),
        present: true,
        size_bytes: Some(1),
        languages: None,
        hotwords: false,
        license: "mit".to_string(),
        approx_ram_mb: 900,
        compatible: true,
        problem: None,
        has_previous: false,
    }
}

#[test]
fn tools_status_uses_the_interface_field_names() {
    let status = ToolsStatus {
        tools_dir: "/t".to_string(),
        tools_dir_source: ToolsDirSource::Setting,
        tools_dir_ascii: true,
        engines: vec![EngineStatus {
            build: EngineBuild::Cpu,
            executable: None,
            version: None,
            managed: false,
            previous_version: None,
            backends: vec!["gigaam".to_string()],
            problem: None,
        }],
        models: vec![model_status()],
        companions: vec![CompanionStatus {
            id: "vad".to_string(),
            role: CompanionRole::Vad,
            title: "VAD".to_string(),
            layer: CatalogLayer::BuiltIn,
            file: "v.bin".to_string(),
            present: false,
            size_bytes: None,
            license: "mit".to_string(),
        }],
        ffmpeg: ExternalTool {
            path: None,
            version: None,
        },
        ffprobe: ExternalTool {
            path: Some("/p".to_string()),
            version: Some("7".to_string()),
        },
        pdf_browser: None,
        effective_models: BTreeMap::from([("ru".to_string(), "gigaam".to_string())]),
        catalog_problems: Vec::new(),
        logical_cpus: 8,
        total_memory_bytes: None,
        available_memory_bytes: None,
        ready: false,
    };
    let value = written(&status);
    assert_eq!(
        keys(&value),
        expect(&[
            "tools_dir",
            "tools_dir_source",
            "tools_dir_ascii",
            "engines",
            "models",
            "companions",
            "ffmpeg",
            "ffprobe",
            "pdf_browser",
            "effective_models",
            "catalog_problems",
            "logical_cpus",
            "total_memory_bytes",
            "available_memory_bytes",
            "ready"
        ])
    );
    assert_eq!(
        keys(&value["engines"][0]),
        expect(&[
            "build",
            "executable",
            "version",
            "managed",
            "previous_version",
            "backends",
            "problem"
        ])
    );
    assert_eq!(
        keys(&value["models"][0]),
        expect(&[
            "id",
            "title",
            "layer",
            "file",
            "present",
            "size_bytes",
            "languages",
            "hotwords",
            "license",
            "approx_ram_mb",
            "compatible",
            "problem",
            "has_previous"
        ])
    );
    assert_eq!(
        keys(&value["companions"][0]),
        expect(&[
            "id",
            "role",
            "title",
            "layer",
            "file",
            "present",
            "size_bytes",
            "license"
        ])
    );
    assert_eq!(value["companions"][0]["role"], json!("vad"));
    assert_eq!(keys(&value["ffmpeg"]), expect(&["path", "version"]));
    round_trip(&status);
}

#[test]
fn resource_samples_use_the_interface_field_names() {
    let sample = ResourceSample {
        at_unix_ms: 1,
        cpu_percent: Some(5.0),
        logical_cpus: 4,
        memory_total_bytes: Some(2),
        memory_available_bytes: None,
        gpu_percent: None,
        gpu_memory_bytes: None,
        processes: vec![ProcessLoad {
            job: 0,
            pid: 7,
            kind: ProcessKind::Browser,
            cpu_percent: None,
            memory_bytes: Some(3),
        }],
    };
    let value = written(&sample);
    assert_eq!(
        keys(&value),
        expect(&[
            "at_unix_ms",
            "cpu_percent",
            "logical_cpus",
            "memory_total_bytes",
            "memory_available_bytes",
            "gpu_percent",
            "gpu_memory_bytes",
            "processes"
        ])
    );
    assert_eq!(
        keys(&value["processes"][0]),
        expect(&["job", "pid", "kind", "cpu_percent", "memory_bytes"])
    );
    round_trip(&sample);
}

#[test]
fn comparison_types_use_the_interface_field_names() {
    let options = written(CompareOptions::default());
    assert_eq!(
        keys(&options),
        expect(&[
            "input",
            "language",
            "start_secs",
            "fragment_secs",
            "models",
            "device",
            "track",
            "speech_detection",
            "clean_audio",
            "tools_dir"
        ])
    );
    assert_eq!(options["fragment_secs"], json!(90));

    let result = CompareResult {
        model_id: "m".to_string(),
        model_title: "M".to_string(),
        ok: true,
        elapsed_secs: 2.0,
        speed: Some(45.0),
        text: "[00:00:00] a".to_string(),
        segments: 1,
        error_code: None,
        error: None,
    };
    assert_eq!(
        keys(&written(&result)),
        expect(&[
            "model_id",
            "model_title",
            "ok",
            "elapsed_secs",
            "speed",
            "text",
            "segments",
            "error_code",
            "error"
        ])
    );
    let started = written(CompareEvent::Started {
        index: 0,
        total: 2,
        model_id: "m".to_string(),
    });
    assert_eq!(
        started,
        json!({"kind": "started", "index": 0, "total": 2, "model_id": "m"})
    );
    let finished = CompareEvent::Finished {
        index: 1,
        total: 2,
        result: result.clone(),
    };
    let value = written(&finished);
    assert_eq!(value["kind"], json!("finished"));
    assert_eq!(keys(&value), expect(&["kind", "index", "total", "result"]));
    round_trip(&finished);

    let report = CompareReport {
        input: "/a.mp3".to_string(),
        language: "ru".to_string(),
        start_secs: 0,
        fragment_secs: 90,
        results: vec![result],
        cancelled: false,
    };
    assert_eq!(
        keys(&written(&report)),
        expect(&[
            "input",
            "language",
            "start_secs",
            "fragment_secs",
            "results",
            "cancelled"
        ])
    );
    round_trip(&report);
}

#[test]
fn catalog_entries_flatten_their_layer_beside_the_entry_fields() {
    let entry: ModelEntry = serde_json::from_value(json!({
        "id": "gigaam",
        "title": "GigaAM",
        "backend": "gigaam-mlv2",
        "engine_backend": "gigaam",
        "source": {"repo": "o/n", "file": "g.gguf"},
        "approx_ram_mb": 900,
        "license": "mit"
    }))
    .unwrap();
    assert!(!entry.hotwords);
    assert_eq!(entry.sha256, None);
    assert_eq!(entry.languages, None);

    let model = CatalogModel {
        entry,
        layer: CatalogLayer::Remote,
    };
    let value = written(&model);
    assert_eq!(
        keys(&value),
        expect(&[
            "id",
            "title",
            "backend",
            "engine_backend",
            "source",
            "hotwords",
            "approx_ram_mb",
            "license",
            "layer"
        ])
    );
    assert_eq!(value["layer"], json!("remote"));
    assert_eq!(keys(&value["source"]), expect(&["repo", "file"]));
    round_trip(&model);
}

#[test]
fn an_install_state_defaults_to_nothing_installed_and_round_trips() {
    let state = InstallState::default();
    assert_eq!(state.schema_version, INSTALL_STATE_SCHEMA_VERSION);
    assert!(state.engines.is_empty() && state.files.is_empty());
    round_trip(&state);
    let parsed: InstallState = serde_json::from_value(json!({"schema_version": 1})).unwrap();
    assert_eq!(parsed, state);

    let mut filled = InstallState::default();
    filled
        .current
        .insert(EngineBuild::Gpu, "0.8.58".to_string());
    filled.files.insert(
        "g.gguf".to_string(),
        InstalledFile {
            sha256: "ab".to_string(),
            size_bytes: 1,
            revision: None,
            installed_utc: "2026-12-10T00:00:00Z".to_string(),
            previous: Some("models/old.gguf".to_string()),
            previous_sha256: None,
        },
    );
    round_trip(&filled);
    assert_eq!(written(&filled)["current"], json!({"gpu": "0.8.58"}));
}

#[test]
fn a_catalog_file_needs_only_its_schema_version() {
    let file: CatalogFile = serde_json::from_value(json!({"schema_version": 1})).unwrap();
    assert!(file.models.is_empty() && file.companions.is_empty());
    assert!(file.preferences.is_empty() && file.fallback_order.is_empty());
    assert!(file.watch.hf_authors.is_empty());
    assert!(serde_json::from_value::<CatalogFile>(json!({"models": []})).is_err());
}

#[test]
fn an_engine_asset_names_its_platform_in_snake_case() {
    let asset: EngineAsset = serde_json::from_value(json!({
        "os": "macos",
        "arch": "aarch64",
        "build": "cpu",
        "asset": "a.zip",
        "executable": "crispasr"
    }))
    .unwrap();
    assert_eq!(asset.os, TargetOs::Macos);
    assert_eq!(asset.arch, TargetArch::Aarch64);
    assert!(asset.args.is_empty());
    assert_eq!(written(TargetArch::X86_64), json!("x86_64"));
    assert_eq!(written(TargetOs::Linux), json!("linux"));
}

#[test]
fn speech_detection_has_the_names_the_interface_sends() {
    let levels = [
        (SpeechDetection::Off, "off"),
        (SpeechDetection::Sensitive, "sensitive"),
        (SpeechDetection::Standard, "standard"),
        (SpeechDetection::Strict, "strict"),
    ];
    for (level, name) in levels {
        assert_eq!(written(level), json!(name));
        assert_eq!(
            serde_json::from_value::<SpeechDetection>(json!(name)).unwrap(),
            level
        );
    }
    assert_eq!(SpeechDetection::default(), SpeechDetection::Standard);
}

#[test]
fn settings_saved_before_the_quality_controls_existed_still_load_with_the_old_behaviour() {
    let saved = json!({
        "schema_version": 1,
        "language": "en",
        "speakers": {"mode": "off"},
        "parallel": 2
    });
    let settings: TranscribeSettings = serde_json::from_value(saved).unwrap();
    assert_eq!(settings.speech_detection, SpeechDetection::Standard);
    assert!(!settings.clean_audio);
    assert_eq!(settings.language, "en");
    assert_eq!(settings.parallel, 2);
    let options: TranscribeOptions =
        serde_json::from_value(json!({"inputs": ["/in/a.mp3"], "language": "ru"})).unwrap();
    assert_eq!(options.speech_detection, SpeechDetection::Standard);
    assert!(!options.clean_audio);
    let compare: CompareOptions =
        serde_json::from_value(json!({"input": "/in/a.mkv", "language": "ru"})).unwrap();
    assert_eq!(compare.speech_detection, SpeechDetection::Standard);
    assert!(!compare.clean_audio);
}
