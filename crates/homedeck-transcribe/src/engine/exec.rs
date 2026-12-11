use std::cell::{Cell, RefCell};
use std::io::Write;
use std::path::Path;

use homedeck_core::CancellationToken;

use super::ResolvedEngine;
use super::command::EngineRequest;
use super::log::{LogEvent, LogParser};
use crate::code;
use crate::model::{Device, SpeakerMode, SpeechDetection, Stage};
use crate::process::{Launcher, Outcome};
use crate::warning;

pub(crate) struct EngineSet {
    pub(crate) gpu: Option<ResolvedEngine>,
    pub(crate) cpu: Option<ResolvedEngine>,
}

impl EngineSet {
    pub(crate) fn for_device(&self, device: Device) -> Option<&ResolvedEngine> {
        match device {
            Device::Cpu => self.cpu.as_ref(),
            Device::Auto => self.gpu.as_ref().or(self.cpu.as_ref()),
        }
    }
}

/// One recognition: the same arguments for whichever build runs it.
pub(crate) struct EngineJob<'a> {
    pub(crate) backend: &'a str,
    pub(crate) model: &'a Path,
    pub(crate) wav: &'a Path,
    pub(crate) out_base: &'a Path,
    pub(crate) language: &'a str,
    pub(crate) threads: u32,
    pub(crate) vad: &'a Path,
    pub(crate) speech: SpeechDetection,
    pub(crate) speakers: SpeakerMode,
    pub(crate) embedder: Option<&'a Path>,
    pub(crate) hotwords: Option<&'a Path>,
    pub(crate) duration_secs: Option<f64>,
    pub(crate) device: Device,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum EngineNote {
    Stage {
        stage: Stage,
        pid: Option<u32>,
    },
    Progress {
        percent: f32,
        processed_secs: Option<f64>,
    },
    Phrase(String),
    Duration(f64),
    Warning(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EngineEnd {
    Finished { device: Device },
    Cancelled,
    Failed { code: &'static str, message: String },
}

enum Attempt {
    Succeeded,
    Cancelled,
    Failed(String),
}

/// Runs the engine for the device asked: the GPU build first when it is `Auto`, then the
/// CPU build if the GPU one fails. The merged output goes to `log`, whose write errors are
/// ignored on purpose: the log is a diagnostic and must not fail a recording.
pub(crate) fn run_engine(
    launcher: &dyn Launcher,
    engines: &EngineSet,
    job: &EngineJob<'_>,
    cancel: &CancellationToken,
    log: &mut dyn Write,
    notify: &mut dyn FnMut(EngineNote),
) -> EngineEnd {
    let Some(first) = engines.for_device(job.device) else {
        return EngineEnd::Failed {
            code: code::ENGINE_MISSING,
            message: "no engine build is installed".to_string(),
        };
    };
    let device_of = |engine: &ResolvedEngine| match engine.build {
        crate::model::EngineBuild::Gpu => Device::Auto,
        crate::model::EngineBuild::Cpu => Device::Cpu,
    };

    let notify = RefCell::new(notify);
    let log = RefCell::new(log);
    let try_engine =
        |engine: &ResolvedEngine| attempt(launcher, engine, job, cancel, &log, &notify);

    match try_engine(first) {
        Attempt::Succeeded => EngineEnd::Finished {
            device: device_of(first),
        },
        Attempt::Cancelled => EngineEnd::Cancelled,
        Attempt::Failed(reason) => {
            let retry_on_cpu =
                job.device == Device::Auto && first.build == crate::model::EngineBuild::Gpu;
            if !retry_on_cpu {
                return failed(reason);
            }
            let Some(cpu) = engines.cpu.as_ref() else {
                (notify.borrow_mut())(EngineNote::Warning(warning::NO_CPU_BUILD));
                return failed(reason);
            };
            let _ = std::fs::remove_file(job.out_base.with_extension("json"));
            (notify.borrow_mut())(EngineNote::Warning(warning::GPU_FAILED_RETRIED_ON_CPU));
            (notify.borrow_mut())(EngineNote::Stage {
                stage: Stage::RetryingOnCpu,
                pid: None,
            });
            match try_engine(cpu) {
                Attempt::Succeeded => EngineEnd::Finished {
                    device: Device::Cpu,
                },
                Attempt::Cancelled => EngineEnd::Cancelled,
                Attempt::Failed(reason) => failed(reason),
            }
        }
    }
}

fn failed(message: String) -> EngineEnd {
    EngineEnd::Failed {
        code: code::ENGINE_FAILED,
        message,
    }
}

fn attempt(
    launcher: &dyn Launcher,
    engine: &ResolvedEngine,
    job: &EngineJob<'_>,
    cancel: &CancellationToken,
    log: &RefCell<&mut dyn Write>,
    notify: &RefCell<&mut dyn FnMut(EngineNote)>,
) -> Attempt {
    let request = EngineRequest {
        engine,
        backend: job.backend,
        model: job.model,
        wav: job.wav,
        out_base: job.out_base,
        language: job.language,
        threads: job.threads,
        vad: job.vad,
        speech: job.speech,
        speakers: job.speakers,
        embedder: job.embedder,
        hotwords: job.hotwords,
    };
    let spec = request.spec();
    let _ = writeln!(log.borrow_mut(), "{}", spec.display());

    let pid = Cell::new(None);
    let parser = RefCell::new(LogParser::new(job.duration_secs));
    let result = launcher.run(
        &spec,
        cancel,
        &mut |started| {
            pid.set(Some(started));
            (notify.borrow_mut())(EngineNote::Stage {
                stage: Stage::LoadingModel,
                pid: Some(started),
            });
        },
        &mut |line| {
            let _ = writeln!(log.borrow_mut(), "{line}");
            for event in parser.borrow_mut().feed(line) {
                let note = match event {
                    LogEvent::Stage(stage) => EngineNote::Stage {
                        stage,
                        pid: pid.get(),
                    },
                    LogEvent::Progress {
                        percent,
                        processed_secs,
                    } => EngineNote::Progress {
                        percent,
                        processed_secs,
                    },
                    LogEvent::Phrase(text) => EngineNote::Phrase(text),
                    LogEvent::Duration(seconds) => EngineNote::Duration(seconds),
                };
                (notify.borrow_mut())(note);
            }
        },
    );
    match result {
        Ok(Outcome {
            cancelled: true, ..
        }) => Attempt::Cancelled,
        Ok(outcome) if outcome.succeeded() => Attempt::Succeeded,
        Ok(outcome) if outcome.timed_out => Attempt::Failed("the engine timed out".to_string()),
        Ok(outcome) => Attempt::Failed(match outcome.code {
            Some(code) => format!("the engine exited with code {code}"),
            None => "the engine was stopped by a signal".to_string(),
        }),
        Err(error) => Attempt::Failed(format!(
            "cannot start {}: {error}",
            engine.executable.display()
        )),
    }
}

#[cfg(test)]
mod extra_tests;
