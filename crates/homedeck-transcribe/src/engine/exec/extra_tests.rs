use std::path::PathBuf;

use super::*;
use crate::context::fixtures::{context, tools};
use crate::model::EngineBuild;
use crate::testing::{FakeLauncher, ScriptedLauncher};

struct Rig {
    tools: crate::context::fixtures::Tools,
    work: tempfile::TempDir,
    launcher: FakeLauncher,
}

fn rig(launcher: FakeLauncher) -> Rig {
    Rig {
        tools: tools(&["gigaam"]),
        work: tempfile::tempdir().unwrap(),
        launcher,
    }
}

fn both(rig: &Rig) -> EngineSet {
    let context = context(&rig.tools, &rig.launcher);
    EngineSet {
        gpu: Some(
            context
                .engines
                .gpu
                .clone()
                .expect("the fixture has a GPU build"),
        ),
        cpu: Some(
            context
                .engines
                .cpu
                .clone()
                .expect("the fixture has a CPU build"),
        ),
    }
}

fn gpu_only(rig: &Rig) -> EngineSet {
    EngineSet {
        cpu: None,
        ..both(rig)
    }
}

fn cpu_only(rig: &Rig) -> EngineSet {
    EngineSet {
        gpu: None,
        ..both(rig)
    }
}

struct Paths {
    model: PathBuf,
    wav: PathBuf,
    out: PathBuf,
    vad: PathBuf,
}

fn paths(rig: &Rig) -> Paths {
    Paths {
        model: rig.work.path().join("m.gguf"),
        wav: rig.work.path().join("audio.wav"),
        out: rig.work.path().join("result"),
        vad: rig.work.path().join("vad.bin"),
    }
}

fn job<'a>(paths: &'a Paths, device: Device) -> EngineJob<'a> {
    EngineJob {
        backend: "gigaam-mlv2",
        model: &paths.model,
        wav: &paths.wav,
        out_base: &paths.out,
        language: "ru",
        threads: 4,
        vad: &paths.vad,
        speech: SpeechDetection::Standard,
        speakers: SpeakerMode::Off,
        embedder: None,
        hotwords: None,
        duration_secs: Some(10.0),
        device,
    }
}

fn run(
    launcher: &dyn Launcher,
    engines: &EngineSet,
    job: &EngineJob<'_>,
    cancel: &CancellationToken,
) -> (EngineEnd, Vec<EngineNote>, String) {
    let mut notes = Vec::new();
    let mut log = Vec::new();
    let end = run_engine(launcher, engines, job, cancel, &mut log, &mut |note| {
        notes.push(note)
    });
    (end, notes, String::from_utf8(log).unwrap())
}

fn failed(end: EngineEnd) -> (&'static str, String) {
    match end {
        EngineEnd::Failed { code, message } => (code, message),
        other => panic!("not a failure: {other:?}"),
    }
}

#[test]
fn auto_prefers_the_gpu_build_and_cpu_only_ever_the_cpu_build() {
    let rig = rig(FakeLauncher::default());
    let engines = both(&rig);
    assert_eq!(
        engines.for_device(Device::Auto).unwrap().build,
        EngineBuild::Gpu
    );
    assert_eq!(
        engines.for_device(Device::Cpu).unwrap().build,
        EngineBuild::Cpu
    );
    assert_eq!(
        cpu_only(&rig).for_device(Device::Auto).unwrap().build,
        EngineBuild::Cpu
    );
    assert!(gpu_only(&rig).for_device(Device::Cpu).is_none());
}

#[test]
fn without_a_usable_build_the_job_fails_before_starting_anything() {
    let rig = rig(FakeLauncher::default());
    let paths = paths(&rig);
    let none = EngineSet {
        gpu: None,
        cpu: None,
    };
    let (end, notes, log) = run(
        &rig.launcher,
        &none,
        &job(&paths, Device::Auto),
        &CancellationToken::new(),
    );
    assert_eq!(failed(end).0, crate::code::ENGINE_MISSING);
    assert!(notes.is_empty() && log.is_empty());

    let (end, _, _) = run(
        &rig.launcher,
        &gpu_only(&rig),
        &job(&paths, Device::Cpu),
        &CancellationToken::new(),
    );
    assert_eq!(failed(end).0, crate::code::ENGINE_MISSING);
    assert!(rig.launcher.engine_runs.lock().unwrap().is_empty());
}

#[test]
fn a_gpu_success_reports_the_loading_stage_with_the_engines_pid() {
    let rig = rig(FakeLauncher::default());
    let paths = paths(&rig);
    let (end, notes, _) = run(
        &rig.launcher,
        &both(&rig),
        &job(&paths, Device::Auto),
        &CancellationToken::new(),
    );
    assert_eq!(
        end,
        EngineEnd::Finished {
            device: Device::Auto
        }
    );
    assert_eq!(
        notes[0],
        EngineNote::Stage {
            stage: Stage::LoadingModel,
            pid: Some(9001)
        }
    );
    assert!(notes.iter().any(|note| matches!(
        note,
        EngineNote::Progress {
            percent,
            processed_secs: Some(_)
        } if *percent == 50.0
    )));
    assert!(
        notes
            .iter()
            .any(|note| matches!(note, EngineNote::Phrase(text) if text.contains("Привет")))
    );
}

#[test]
fn the_log_starts_with_the_command_and_keeps_every_engine_line() {
    let rig = rig(FakeLauncher::default());
    let paths = paths(&rig);
    let (_, _, log) = run(
        &rig.launcher,
        &both(&rig),
        &job(&paths, Device::Auto),
        &CancellationToken::new(),
    );
    let mut lines = log.lines();
    let command = lines.next().unwrap();
    assert!(command.contains("--backend gigaam-mlv2"));
    assert!(command.contains("-l ru"));
    assert!(command.contains("-t 4"));
    for line in crate::testing::ENGINE_LINES {
        assert!(log.contains(line), "{line}");
    }
}

#[test]
fn a_failing_gpu_retries_on_the_cpu_and_says_so_in_order() {
    let rig = rig(FakeLauncher {
        gpu_exit: 1,
        ..FakeLauncher::default()
    });
    let paths = paths(&rig);
    let (end, notes, log) = run(
        &rig.launcher,
        &both(&rig),
        &job(&paths, Device::Auto),
        &CancellationToken::new(),
    );
    assert_eq!(
        end,
        EngineEnd::Finished {
            device: Device::Cpu
        }
    );
    let warn = notes
        .iter()
        .position(|note| *note == EngineNote::Warning(warning::GPU_FAILED_RETRIED_ON_CPU))
        .unwrap();
    assert_eq!(
        notes[warn + 1],
        EngineNote::Stage {
            stage: Stage::RetryingOnCpu,
            pid: None
        }
    );
    assert_eq!(log.matches("--backend").count(), 2);
    assert_eq!(
        *rig.launcher.engine_runs.lock().unwrap(),
        [(true, "ru".to_string()), (false, "ru".to_string())]
    );
}

#[test]
fn a_half_written_result_of_the_failed_attempt_is_removed_before_the_retry() {
    let rig = rig(FakeLauncher {
        gpu_exit: 1,
        cpu_exit: 1,
        ..FakeLauncher::default()
    });
    let paths = paths(&rig);
    std::fs::write(paths.out.with_extension("json"), "{\"stale\": true}").unwrap();
    let (end, _, _) = run(
        &rig.launcher,
        &both(&rig),
        &job(&paths, Device::Auto),
        &CancellationToken::new(),
    );
    assert_eq!(failed(end).0, crate::code::ENGINE_FAILED);
    assert!(!paths.out.with_extension("json").exists());
}

#[test]
fn a_failing_gpu_without_a_cpu_build_warns_and_fails_without_a_retry() {
    let rig = rig(FakeLauncher {
        gpu_exit: 3,
        ..FakeLauncher::default()
    });
    let paths = paths(&rig);
    let (end, notes, _) = run(
        &rig.launcher,
        &gpu_only(&rig),
        &job(&paths, Device::Auto),
        &CancellationToken::new(),
    );
    let (code, message) = failed(end);
    assert_eq!(code, crate::code::ENGINE_FAILED);
    assert_eq!(message, "the engine exited with code 3");
    assert!(notes.contains(&EngineNote::Warning(warning::NO_CPU_BUILD)));
    assert!(!notes.iter().any(|note| matches!(
        note,
        EngineNote::Stage {
            stage: Stage::RetryingOnCpu,
            ..
        }
    )));
    assert_eq!(rig.launcher.engine_runs.lock().unwrap().len(), 1);
}

#[test]
fn the_cpu_device_fails_for_good_on_its_first_failure() {
    let rig = rig(FakeLauncher {
        cpu_exit: 2,
        ..FakeLauncher::default()
    });
    let paths = paths(&rig);
    let (end, notes, _) = run(
        &rig.launcher,
        &both(&rig),
        &job(&paths, Device::Cpu),
        &CancellationToken::new(),
    );
    assert_eq!(failed(end).1, "the engine exited with code 2");
    assert!(
        !notes
            .iter()
            .any(|note| matches!(note, EngineNote::Warning(_)))
    );
    assert_eq!(
        *rig.launcher.engine_runs.lock().unwrap(),
        [(false, "ru".to_string())]
    );
}

#[test]
fn a_cancelled_engine_is_not_retried_and_not_a_failure() {
    let rig = rig(FakeLauncher {
        engine_hold: std::time::Duration::from_secs(30),
        ..FakeLauncher::default()
    });
    let paths = paths(&rig);
    let cancel = CancellationToken::new();
    cancel.cancel();
    let (end, notes, _) = run(
        &rig.launcher,
        &both(&rig),
        &job(&paths, Device::Auto),
        &cancel,
    );
    assert_eq!(end, EngineEnd::Cancelled);
    assert_eq!(rig.launcher.engine_runs.lock().unwrap().len(), 1);
    assert!(
        !notes
            .iter()
            .any(|note| matches!(note, EngineNote::Warning(_)))
    );
}

#[test]
fn an_engine_stopped_by_a_signal_or_a_timeout_or_unable_to_start_says_which() {
    let rig = rig(FakeLauncher::default());
    let paths = paths(&rig);
    let engines = cpu_only(&rig);
    let cancel = CancellationToken::new();

    let signalled = ScriptedLauncher::new(&[], Outcome::default());
    let (end, _, _) = run(&signalled, &engines, &job(&paths, Device::Cpu), &cancel);
    assert_eq!(failed(end).1, "the engine was stopped by a signal");

    let timed_out = ScriptedLauncher::new(
        &[],
        Outcome {
            code: None,
            cancelled: false,
            timed_out: true,
        },
    );
    let (end, _, _) = run(&timed_out, &engines, &job(&paths, Device::Cpu), &cancel);
    assert_eq!(failed(end).1, "the engine timed out");

    let (end, _, _) = run(
        &ScriptedLauncher::failing_to_start(),
        &engines,
        &job(&paths, Device::Cpu),
        &cancel,
    );
    assert!(failed(end).1.starts_with("cannot start "));
}

#[test]
fn a_sink_that_cannot_be_written_never_fails_the_recording() {
    struct Broken;
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("disk full"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::other("disk full"))
        }
    }
    let rig = rig(FakeLauncher::default());
    let paths = paths(&rig);
    let end = run_engine(
        &rig.launcher,
        &both(&rig),
        &job(&paths, Device::Auto),
        &CancellationToken::new(),
        &mut Broken,
        &mut |_| {},
    );
    assert!(matches!(end, EngineEnd::Finished { .. }));
}

#[test]
fn the_engine_reads_the_language_the_job_names() {
    let rig = rig(FakeLauncher::default());
    let paths = paths(&rig);
    let mut english = job(&paths, Device::Auto);
    english.language = "en";
    run(
        &rig.launcher,
        &both(&rig),
        &english,
        &CancellationToken::new(),
    );
    assert_eq!(
        *rig.launcher.engine_runs.lock().unwrap(),
        [(true, "en".to_string())]
    );
}
