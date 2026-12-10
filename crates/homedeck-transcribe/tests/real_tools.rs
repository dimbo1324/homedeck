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

/// Cancels a real run of a recording long enough to still be recognising, and checks that
/// the engine is gone, the job is reported cancelled and the work folder is left empty.
/// Same requirements as above; give a recording of a few minutes.
#[test]
#[ignore = "needs the real engine, models and a sample recording"]
fn a_real_run_stops_promptly_when_cancelled() {
    let Some(sample) = std::env::var_os("HOMEDECK_TRANSCRIBE_LONG_SAMPLE").map(PathBuf::from)
    else {
        eprintln!("skipped: set HOMEDECK_TRANSCRIBE_LONG_SAMPLE to a recording of a few minutes");
        return;
    };
    let language =
        std::env::var("HOMEDECK_TRANSCRIBE_LANGUAGE").unwrap_or_else(|_| "ru".to_string());
    let destination =
        std::env::temp_dir().join(format!("homedeck-transcribe-cancel-{}", std::process::id()));
    let options = TranscribeOptions {
        inputs: vec![sample],
        language,
        destination: Some(destination),
        ..TranscribeOptions::default()
    };

    let cancel = CancellationToken::new();
    let engine_pid = Mutex::new(None);
    let started = std::time::Instant::now();
    let report = std::thread::scope(|scope| {
        let canceller = cancel.clone();
        scope.spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(8));
            canceller.cancel();
        });
        run(&options, &BTreeMap::new(), &cancel, &|event| {
            if let TranscribeEvent::Stage {
                pid: Some(pid),
                process: Some(homedeck_transcribe::ProcessKind::Engine),
                ..
            } = event
            {
                *engine_pid.lock().unwrap() = Some(pid);
            }
        })
        .unwrap()
    });
    let took = started.elapsed();
    eprintln!("stopped after {took:?}: {:#?}", report.jobs[0]);

    assert!(report.cancelled);
    assert_eq!(report.jobs[0].status, JobStatus::Cancelled);
    assert!(took < std::time::Duration::from_secs(20), "took {took:?}");
    let pid = engine_pid.lock().unwrap().expect("the engine started");
    let still_running = homedeck_system::list_processes()
        .unwrap()
        .iter()
        .any(|process| process.pid == pid);
    assert!(!still_running, "engine {pid} is still running");

    let tools = status(None, &BTreeMap::new());
    let work = PathBuf::from(&tools.tools_dir).join("work");
    let left: Vec<_> = std::fs::read_dir(&work)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .collect()
        })
        .unwrap_or_default();
    assert!(left.is_empty(), "left in {}: {left:?}", work.display());
}
