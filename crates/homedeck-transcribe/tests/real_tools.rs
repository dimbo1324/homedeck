use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use homedeck_core::CancellationToken;
use homedeck_transcribe::{
    DocumentLanguage, JobStatus, TranscribeEvent, TranscribeOptions, plan, run, status,
};

/// Needs the real tools folder (`HOMEDECK_TRANSCRIBE_TOOLS` or `~/tools/transcribe`),
/// ffmpeg on `PATH` and a short recording named by `HOMEDECK_TRANSCRIBE_SAMPLE`.
/// Run with `cargo test -p homedeck-transcribe --test real_tools -- --ignored --nocapture`.
#[test]
#[ignore = "needs the real engine, models and a sample recording"]
fn a_real_recording_is_transcribed_end_to_end() {
    let Some(sample) = std::env::var_os("HOMEDECK_TRANSCRIBE_SAMPLE").map(PathBuf::from) else {
        eprintln!("skipped: set HOMEDECK_TRANSCRIBE_SAMPLE to a short recording");
        return;
    };
    let language =
        std::env::var("HOMEDECK_TRANSCRIBE_LANGUAGE").unwrap_or_else(|_| "ru".to_string());
    let destination =
        std::env::temp_dir().join(format!("homedeck-transcribe-real-{}", std::process::id()));

    let tools = status(None, &BTreeMap::new());
    eprintln!(
        "tools: {} ready={} engines={:?}",
        tools.tools_dir,
        tools.ready,
        tools
            .engines
            .iter()
            .map(|engine| (engine.build, engine.version.clone(), engine.backends.len()))
            .collect::<Vec<_>>()
    );
    assert!(tools.ready, "the tools folder is not ready: {tools:#?}");

    let options = TranscribeOptions {
        inputs: vec![sample],
        language,
        document_language: DocumentLanguage::En,
        destination: Some(destination.clone()),
        ..TranscribeOptions::default()
    };
    let planned = plan(&options, &BTreeMap::new()).unwrap();
    eprintln!("plan: {:#?}", planned.jobs);

    let events = Mutex::new(Vec::new());
    let report = run(
        &options,
        &BTreeMap::new(),
        &CancellationToken::new(),
        &|event| {
            if let TranscribeEvent::Stage {
                job, stage, pid, ..
            } = &event
            {
                eprintln!("job {job}: {stage:?} pid={pid:?}");
            }
            events.lock().unwrap().push(event);
        },
    )
    .unwrap();

    let job = &report.jobs[0];
    eprintln!("result: {job:#?}");
    assert_eq!(job.status, JobStatus::Done, "{job:?}");
    assert!(job.segments > 0);
    for output in &job.outputs {
        assert!(PathBuf::from(&output.path).is_file(), "{}", output.path);
    }
    eprintln!("outputs are in {}", destination.display());
}
