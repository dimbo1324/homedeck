use super::*;
use crate::context::fixtures::{context, tools};
use crate::model::{Device, InputProblem};
use crate::testing::FakeLauncher;

fn media(dir: &Path, names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| {
            let path = dir.join(name);
            std::fs::write(&path, b"x").unwrap();
            path
        })
        .collect()
}

fn options(inputs: Vec<PathBuf>, destination: &Path) -> TranscribeOptions {
    TranscribeOptions {
        inputs,
        language: "ru".to_string(),
        destination: Some(destination.to_path_buf()),
        ..TranscribeOptions::default()
    }
}

fn prepared(
    launcher: &FakeLauncher,
    models: &[&str],
    options: &TranscribeOptions,
) -> Result<Prepared> {
    let tools = tools(models);
    let context = context(&tools, launcher);
    prepare(
        &context,
        options,
        &BTreeMap::new(),
        &CancellationToken::new(),
    )
}

fn launcher() -> FakeLauncher {
    FakeLauncher::default().with_default_probe(60.0, 1)
}

#[test]
fn one_recording_plans_one_folder_under_the_destination() {
    let work = tempfile::tempdir().unwrap();
    let inputs = media(work.path(), &["talk.mp3"]);
    let out = work.path().join("out");
    let prepared = prepared(&launcher(), &["gigaam"], &options(inputs, &out)).unwrap();
    assert_eq!(prepared.plan.batch_folder, None);
    assert_eq!(prepared.jobs.len(), 1);
    assert_eq!(prepared.jobs[0].folder, out.join("talk"));
    assert_eq!(prepared.plan.jobs[0].model_id, "gigaam");
    assert_eq!(prepared.plan.threads_per_job, 8);
    assert!(!out.exists());
}

#[test]
fn several_recordings_get_a_batch_folder_and_the_rejected_are_listed() {
    let work = tempfile::tempdir().unwrap();
    let mut inputs = media(work.path(), &["a.mp3", "b.mp3"]);
    inputs.push(work.path().join("gone.mp3"));
    let out = work.path().join("out");
    let mut chosen = options(inputs, &out);
    chosen.parallel = 2;
    let prepared = prepared(&launcher(), &["gigaam"], &chosen).unwrap();
    assert!(
        prepared
            .plan
            .batch_folder
            .unwrap()
            .contains("homedeck-transcripts_")
    );
    assert_eq!(prepared.plan.jobs.len(), 2);
    assert_eq!(prepared.plan.rejected.len(), 1);
    assert_eq!(prepared.plan.threads_per_job, 4);
}

#[test]
fn invalid_options_are_refused_with_their_errors() {
    let work = tempfile::tempdir().unwrap();
    let inputs = media(work.path(), &["a.mp3"]);
    let out = work.path().join("out");
    let base = options(inputs, &out);
    let run = |change: &dyn Fn(&mut TranscribeOptions)| {
        let mut changed = base.clone();
        change(&mut changed);
        prepared(&launcher(), &["gigaam"], &changed).err().unwrap()
    };
    assert!(matches!(
        run(&|o| o.inputs.clear()),
        TranscribeError::NoInputs
    ));
    assert!(matches!(
        run(&|o| o.language = "RU".into()),
        TranscribeError::BadLanguage(_)
    ));
    assert!(matches!(
        run(&|o| o.language = "rus".into()),
        TranscribeError::BadLanguage(_)
    ));
    assert!(matches!(
        run(&|o| o.parallel = 0),
        TranscribeError::BadParallel { .. }
    ));
    assert!(matches!(
        run(&|o| o.parallel = 11),
        TranscribeError::BadParallel { .. }
    ));
    assert!(matches!(
        run(&|o| o.destination = None),
        TranscribeError::NoDestination
    ));
    assert!(matches!(
        run(&|o| o.destination = Some(PathBuf::from("relative/out"))),
        TranscribeError::Destination { .. }
    ));
    assert!(matches!(
        run(&|o| o.hotwords_file = Some(PathBuf::from("/nope/words.txt"))),
        TranscribeError::HotwordsMissing(_)
    ));
    assert!(matches!(
        run(&|o| o.model = Some("nope".into())),
        TranscribeError::UnknownModel(_)
    ));
    assert!(matches!(
        run(&|o| o.language = "ja".into()),
        TranscribeError::NoModelForLanguage(_)
    ));
}

#[test]
fn a_destination_under_a_file_is_refused() {
    let work = tempfile::tempdir().unwrap();
    let inputs = media(work.path(), &["a.mp3"]);
    let file = work.path().join("file.txt");
    std::fs::write(&file, b"").unwrap();
    let error = prepared(
        &launcher(),
        &["gigaam"],
        &options(inputs.clone(), &file.join("out")),
    )
    .err()
    .unwrap();
    assert!(matches!(error, TranscribeError::Destination { .. }));
    let error = prepared(&launcher(), &["gigaam"], &options(inputs, &file))
        .err()
        .unwrap();
    assert!(matches!(error, TranscribeError::Destination { .. }));
}

#[test]
fn missing_tools_are_refused_in_order() {
    let work = tempfile::tempdir().unwrap();
    let inputs = media(work.path(), &["a.mp3"]);
    let chosen = options(inputs, &work.path().join("out"));
    let launcher = launcher();

    let tools = tools(&["gigaam"]);
    let mut context = context(&tools, &launcher);
    context.host.ffprobe = None;
    let none = CancellationToken::new();
    assert!(matches!(
        prepare(&context, &chosen, &BTreeMap::new(), &none)
            .err()
            .unwrap(),
        TranscribeError::FfmpegMissing("ffprobe")
    ));

    let vad = context
        .catalog
        .companion(CompanionRole::Vad)
        .unwrap()
        .entry
        .source
        .file
        .clone();
    context.host.ffprobe = Some(PathBuf::from("ffprobe"));
    std::fs::remove_file(context.layout.model_file(&vad)).unwrap();
    assert!(matches!(
        prepare(&context, &chosen, &BTreeMap::new(), &none)
            .err()
            .unwrap(),
        TranscribeError::CompanionMissing(_)
    ));

    let mut without = chosen.clone();
    without.speakers = SpeakerMode::Off;
    assert!(matches!(
        prepare(&context, &without, &BTreeMap::new(), &none)
            .err()
            .unwrap(),
        TranscribeError::CompanionMissing(_)
    ));

    context.engines.gpu = None;
    context.engines.cpu = None;
    assert!(matches!(
        prepare(&context, &chosen, &BTreeMap::new(), &none)
            .err()
            .unwrap(),
        TranscribeError::EngineMissing(_)
    ));
}

#[test]
fn the_speaker_embedder_is_needed_only_when_speakers_are_separated() {
    let work = tempfile::tempdir().unwrap();
    let inputs = media(work.path(), &["a.mp3"]);
    let tools = tools(&["gigaam"]);
    let launcher = launcher();
    let context = context(&tools, &launcher);
    let embedder = context
        .catalog
        .companion(CompanionRole::SpeakerEmbedder)
        .unwrap()
        .entry
        .source
        .file
        .clone();
    std::fs::remove_file(context.layout.model_file(&embedder)).unwrap();
    let mut chosen = options(inputs, &work.path().join("out"));
    let none = CancellationToken::new();
    assert!(matches!(
        prepare(&context, &chosen, &BTreeMap::new(), &none)
            .err()
            .unwrap(),
        TranscribeError::CompanionMissing(_)
    ));
    chosen.speakers = SpeakerMode::Off;
    let prepared = prepare(&context, &chosen, &BTreeMap::new(), &none).unwrap();
    assert!(prepared.embedder.is_none());
}

#[test]
fn overrides_change_the_language_and_the_model_of_one_recording() {
    let work = tempfile::tempdir().unwrap();
    let inputs = media(work.path(), &["a.mp3", "b.mp3"]);
    let mut chosen = options(inputs.clone(), &work.path().join("out"));
    chosen.overrides.push(FileOverride {
        path: inputs[1].clone(),
        language: Some("en".to_string()),
        track: None,
    });
    let prepared = prepared(&launcher(), &["gigaam", "cohere"], &chosen).unwrap();
    assert_eq!(prepared.plan.jobs[0].model_id, "gigaam");
    assert_eq!(prepared.plan.jobs[1].language, "en");
    assert_eq!(prepared.plan.jobs[1].model_id, "cohere");
}

#[test]
fn an_override_track_without_audio_rejects_only_that_recording() {
    let work = tempfile::tempdir().unwrap();
    let inputs = media(work.path(), &["a.mp3", "b.mp3"]);
    let mut chosen = options(inputs.clone(), &work.path().join("out"));
    chosen.overrides.push(FileOverride {
        path: inputs[1].clone(),
        language: None,
        track: Some(3),
    });
    let prepared = prepared(&launcher(), &["gigaam"], &chosen).unwrap();
    assert_eq!(prepared.plan.jobs.len(), 1);
    assert_eq!(
        prepared.plan.rejected[0].problem,
        Some(InputProblem::NoAudio { track: 3 })
    );
}

#[test]
fn warnings_name_low_memory_ignored_hotwords_and_a_missing_browser() {
    let work = tempfile::tempdir().unwrap();
    let inputs = media(work.path(), &["a.mp3"]);
    let words = work.path().join("words.txt");
    std::fs::write(&words, "x").unwrap();
    let mut chosen = options(inputs, &work.path().join("out"));
    chosen.hotwords_file = Some(words);
    let tools = tools(&["gigaam"]);
    let launcher = launcher();
    let mut context = context(&tools, &launcher);
    context.host.available_memory = Some(1 << 30);
    context.host.browser = None;
    let prepared = prepare(
        &context,
        &chosen,
        &BTreeMap::new(),
        &CancellationToken::new(),
    )
    .unwrap();
    assert!(!prepared.plan.forecast.fits);
    assert_eq!(prepared.plan.forecast.needed_bytes, 2600 * 1024 * 1024);
    assert_eq!(
        prepared.plan.warnings,
        [
            warning::LOW_MEMORY,
            warning::HOTWORDS_IGNORED,
            warning::PDF_NO_BROWSER
        ]
    );
}

#[test]
fn the_forecast_multiplies_the_heaviest_model_by_the_running_jobs() {
    let work = tempfile::tempdir().unwrap();
    let inputs = media(work.path(), &["a.mp3", "b.mp3", "c.mp3"]);
    let mut chosen = options(inputs, &work.path().join("out"));
    chosen.parallel = 2;
    chosen.device = Device::Cpu;
    let prepared = prepared(&launcher(), &["gigaam"], &chosen).unwrap();
    assert_eq!(prepared.plan.forecast.needed_bytes, 2 * 2600 * 1024 * 1024);
    assert!(prepared.plan.forecast.fits);
}

#[test]
fn a_result_file_may_not_replace_a_recording() {
    let work = tempfile::tempdir().unwrap();
    let out = work.path().join("out");
    std::fs::create_dir_all(out.join("talk")).unwrap();
    let source = out.join("talk").join("talk.md");
    std::fs::write(&source, b"x").unwrap();
    let accepted = DiscoveredInput {
        path: display_path(&source),
        name: "talk.md".to_string(),
        size_bytes: 1,
        duration_secs: None,
        audio_tracks: None,
        problem: None,
    };
    let error = refuse_source_overwrites(
        &[accepted],
        &[out.join("talk")],
        &["talk".to_string()],
        &OutputFormat::ALL.into_iter().collect(),
    )
    .unwrap_err();
    assert!(matches!(error, TranscribeError::Destination { .. }));
}
