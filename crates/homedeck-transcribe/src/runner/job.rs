use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{LineWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use homedeck_core::time::UtcDateTime;
use homedeck_core::{CancellationToken, display_path};
use serde_json::{Value, json};

use super::report::Reporter;
use crate::context::Context;
use crate::documents::{Labels, RunInfo, Transcript, printable_page};
use crate::engine::{EngineEnd, EngineJob, EngineNote, run_engine};
use crate::layout::write_atomically;
use crate::media::extract_spec;
use crate::model::{
    Device, JobResult, JobStatus, LogLevel, OutputFile, OutputFormat, OutputKind, ProcessKind,
    Stage, TranscribeOptions,
};
use crate::pdf::{PdfFailure, print_pdf};
use crate::plan::{Prepared, PreparedJob};
use crate::{code, warning};

pub(crate) struct JobEnv<'a, 'c> {
    pub(crate) context: &'a Context<'c>,
    pub(crate) options: &'a TranscribeOptions,
    pub(crate) prepared: &'a Prepared,
    pub(crate) threads: u32,
    pub(crate) cancel: &'a CancellationToken,
    pub(crate) reporter: &'a Reporter<'a>,
}

enum Stop {
    Cancelled,
    Failed(&'static str, String),
}

#[derive(Default)]
struct Stats {
    device: Option<Device>,
    speakers: Option<u32>,
    segments: usize,
    duration_secs: Option<f64>,
    outputs: Vec<OutputFile>,
}

struct WorkDir(PathBuf);

impl Drop for WorkDir {
    /// A browser that has just printed may still hold its profile files for a moment.
    fn drop(&mut self) {
        for attempt in 0..5 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            if attempt < 4 {
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        }
    }
}

pub(crate) fn cancelled_result(job: &PreparedJob) -> JobResult {
    JobResult {
        job: job.plan.job,
        status: JobStatus::Cancelled,
        outputs: Vec::new(),
        error_code: Some(code::CANCELLED.to_string()),
        error: None,
        warnings: Vec::new(),
        device_used: None,
        elapsed_secs: 0.0,
        duration_secs: job.plan.duration_secs,
        speakers: None,
        segments: 0,
    }
}

pub(crate) fn run_job(env: &JobEnv<'_, '_>, job: &PreparedJob) -> JobResult {
    let index = job.plan.job;
    let started = Instant::now();
    env.reporter.job_started(index);
    let mut warnings = Vec::new();
    let mut stats = Stats {
        duration_secs: job.plan.duration_secs,
        ..Stats::default()
    };
    let outcome = execute(env, job, &mut warnings, &mut stats, started);

    let log_path = job.folder.join(format!("{}.transcribe.log", job.base_name));
    if log_path.is_file() {
        stats.outputs.push(OutputFile {
            kind: OutputKind::Log,
            path: display_path(&log_path),
        });
    }
    let (status, error_code, error) = match outcome {
        Ok(()) => (JobStatus::Done, None, None),
        Err(Stop::Cancelled) => (
            JobStatus::Cancelled,
            Some(code::CANCELLED.to_string()),
            None,
        ),
        Err(Stop::Failed(failure_code, message)) => {
            env.reporter.log(
                Some(index),
                LogLevel::Error,
                &format!("{}: {message}", job.file_name),
            );
            (
                JobStatus::Failed,
                Some(failure_code.to_string()),
                Some(message),
            )
        }
    };
    let result = JobResult {
        job: index,
        status,
        outputs: stats.outputs,
        error_code,
        error,
        warnings,
        device_used: stats.device,
        elapsed_secs: started.elapsed().as_secs_f64(),
        duration_secs: stats.duration_secs,
        speakers: stats.speakers,
        segments: stats.segments,
    };
    env.reporter.job_finished(result.clone());
    result
}

fn failed_write(path: &Path, error: &std::io::Error) -> Stop {
    Stop::Failed(
        code::WRITE_FAILED,
        format!("cannot write {}: {error}", path.display()),
    )
}

fn execute(
    env: &JobEnv<'_, '_>,
    job: &PreparedJob,
    warnings: &mut Vec<String>,
    stats: &mut Stats,
    started: Instant,
) -> Result<(), Stop> {
    let context = env.context;
    let index = job.plan.job;
    let reporter = env.reporter;

    std::fs::create_dir_all(&job.folder).map_err(|error| failed_write(&job.folder, &error))?;
    let log_path = job.folder.join(format!("{}.transcribe.log", job.base_name));
    let log_file = File::create(&log_path).map_err(|error| failed_write(&log_path, &error))?;
    let mut log = LineWriter::new(log_file);

    let stamp = UtcDateTime::now().format_compact();
    let work = WorkDir(
        context
            .layout
            .work_dir()
            .join(format!("{stamp}-{}-{index}", std::process::id())),
    );
    std::fs::create_dir_all(&work.0).map_err(|error| failed_write(&work.0, &error))?;
    let wav = work.0.join("audio.wav");

    let (ffmpeg, _) = context
        .require_tools()
        .map_err(|error| Stop::Failed(error.code(), error.to_string()))?;
    let extraction = extract_spec(
        ffmpeg,
        &job.source,
        job.plan.track,
        &wav,
        None,
        env.options.clean_audio,
    );
    let _ = writeln!(log, "{}", extraction.display());
    let extracted = context.launcher.run(
        &extraction,
        env.cancel,
        &mut |pid| {
            reporter.stage(
                index,
                Stage::ExtractingAudio,
                Some(pid),
                Some(ProcessKind::Ffmpeg),
            )
        },
        &mut |line| {
            let _ = writeln!(log, "{line}");
        },
    );
    match extracted {
        Ok(outcome) if outcome.cancelled => return Err(Stop::Cancelled),
        Ok(outcome) if outcome.succeeded() && wav.is_file() => {}
        Ok(_) => {
            return Err(Stop::Failed(
                code::EXTRACT_FAILED,
                format!("ffmpeg could not extract audio track {}", job.plan.track),
            ));
        }
        Err(error) => {
            return Err(Stop::Failed(
                code::EXTRACT_FAILED,
                format!("cannot start ffmpeg: {error}"),
            ));
        }
    }

    let hotwords = prepare_hotwords(env, job, &work.0, warnings)?;
    let model_path = context.layout.model_file(&job.model.source.file);
    let out_base = work.0.join("result");
    let engine_job = EngineJob {
        backend: &job.model.backend,
        model: &model_path,
        wav: &wav,
        out_base: &out_base,
        language: &job.plan.language,
        threads: env.threads,
        vad: &env.prepared.vad,
        speech: env.options.speech_detection,
        speakers: env.options.speakers,
        embedder: env.prepared.embedder.as_deref(),
        hotwords: hotwords.as_deref(),
        duration_secs: job.plan.duration_secs,
        device: env.options.device,
    };
    let engine_duration = Cell::new(None);
    let job_warnings = RefCell::new(&mut *warnings);
    let end = run_engine(
        context.launcher,
        &context.engines,
        &engine_job,
        env.cancel,
        &mut log,
        &mut |note| match note {
            EngineNote::Stage { stage, pid } => {
                reporter.stage(index, stage, pid, pid.map(|_| ProcessKind::Engine));
            }
            EngineNote::Progress {
                percent,
                processed_secs,
            } => reporter.progress(index, percent, processed_secs),
            EngineNote::Phrase(text) => reporter.log(Some(index), LogLevel::Info, &text),
            EngineNote::Duration(seconds) => engine_duration.set(Some(seconds)),
            EngineNote::Warning(code) => {
                job_warnings.borrow_mut().push(code.to_string());
                reporter.log(
                    Some(index),
                    LogLevel::Warning,
                    &format!("{}: {code}", job.file_name),
                );
            }
        },
    );
    match end {
        EngineEnd::Cancelled => return Err(Stop::Cancelled),
        EngineEnd::Failed { code, message } => return Err(Stop::Failed(code, message)),
        EngineEnd::Finished { device } => stats.device = Some(device),
    }

    let result_path = out_base.with_extension("json");
    let data: Value = std::fs::read_to_string(&result_path)
        .map_err(|error| {
            Stop::Failed(
                code::BAD_ENGINE_OUTPUT,
                format!("the engine wrote no result: {error}"),
            )
        })
        .and_then(|text| {
            serde_json::from_str(&text).map_err(|error| {
                Stop::Failed(
                    code::BAD_ENGINE_OUTPUT,
                    format!("the engine's result is not valid JSON: {error}"),
                )
            })
        })
        .and_then(|value: Value| {
            if value.is_object() {
                Ok(value)
            } else {
                Err(Stop::Failed(
                    code::BAD_ENGINE_OUTPUT,
                    "the engine's result is not a JSON object".to_string(),
                ))
            }
        })?;

    reporter.stage(index, Stage::WritingDocuments, None, None);
    let transcript = Transcript::from_crispasr(&data);
    let last_end = transcript
        .segments
        .iter()
        .map(|segment| segment.end_ms)
        .max()
        .map(|milliseconds| milliseconds as f64 / 1000.0);
    let duration = job
        .plan
        .duration_secs
        .or(engine_duration.get())
        .or(last_end)
        .unwrap_or(0.0);
    stats.duration_secs = Some(duration);
    stats.segments = transcript.segments.len();
    stats.speakers = transcript
        .has_speakers()
        .then(|| transcript.speaking_time().len() as u32);

    let info = RunInfo {
        file_name: job.file_name.clone(),
        duration_s: duration,
        language: job.plan.language.clone(),
        model_title: job.model.title.clone(),
        finished_utc: UtcDateTime::now().format_iso8601_utc(),
        elapsed_s: Some(started.elapsed().as_secs_f64()),
    };
    let labels = Labels(env.options.document_language);
    let mut written = Vec::new();
    let mut write = |kind: OutputKind, extension: &str, text: String| -> Result<(), Stop> {
        let path = job.folder.join(format!("{}.{extension}", job.base_name));
        write_atomically(&path, text.as_bytes())
            .map_err(|error| Stop::Failed(code::WRITE_FAILED, error.to_string()))?;
        written.push(OutputFile {
            kind,
            path: display_path(&path),
        });
        Ok(())
    };
    let formats = &env.options.formats;
    if formats.contains(&OutputFormat::Markdown) {
        write(
            OutputKind::Markdown,
            "md",
            transcript.markdown(&info, labels),
        )?;
    }
    if formats.contains(&OutputFormat::Text) {
        write(
            OutputKind::Text,
            "txt",
            transcript.plain_text(&info, labels),
        )?;
    }
    if formats.contains(&OutputFormat::Json) {
        let mut data = data;
        data["transcribe"] = json!({
            "file_name": info.file_name,
            "duration_s": info.duration_s,
            "language": info.language,
            "model_id": job.model.id,
            "model_title": info.model_title,
            "finished_utc": info.finished_utc,
            "elapsed_s": info.elapsed_s,
            "device": stats.device,
        });
        let text = serde_json::to_string_pretty(&data)
            .map_err(|error| Stop::Failed(code::WRITE_FAILED, error.to_string()))?;
        write(OutputKind::Json, "json", text)?;
    }
    stats.outputs.extend(written);

    if formats.contains(&OutputFormat::Pdf) {
        let page = printable_page(&transcript, &info, labels);
        print_document(env, job, &page, &work.0, warnings, stats, &mut log)?;
    }
    Ok(())
}

fn prepare_hotwords(
    env: &JobEnv<'_, '_>,
    job: &PreparedJob,
    work: &Path,
    warnings: &mut Vec<String>,
) -> Result<Option<PathBuf>, Stop> {
    let Some(source) = &env.options.hotwords_file else {
        return Ok(None);
    };
    if !job.model.hotwords {
        warnings.push(warning::HOTWORDS_IGNORED.to_string());
        env.reporter.log(
            Some(job.plan.job),
            LogLevel::Warning,
            &format!("{}: {}", job.file_name, warning::HOTWORDS_IGNORED),
        );
        return Ok(None);
    }
    let copy = work.join("hotwords.txt");
    std::fs::copy(source, &copy).map_err(|error| failed_write(&copy, &error))?;
    Ok(Some(copy))
}

fn print_document(
    env: &JobEnv<'_, '_>,
    job: &PreparedJob,
    page: &str,
    work: &Path,
    warnings: &mut Vec<String>,
    stats: &mut Stats,
    log: &mut dyn Write,
) -> Result<(), Stop> {
    let index = job.plan.job;
    let reporter = env.reporter;
    let mut warn = |code: &'static str, detail: &str| {
        warnings.push(code.to_string());
        let _ = writeln!(log, "warning {code}: {detail}");
        reporter.log(
            Some(index),
            LogLevel::Warning,
            &format!("{}: {code}", job.file_name),
        );
    };
    let Some(browser) = env.context.host.browser.as_deref() else {
        warn(
            warning::PDF_NO_BROWSER,
            "no Chromium-based browser was found",
        );
        return Ok(());
    };
    let target = job.folder.join(format!("{}.pdf", job.base_name));
    let printed = print_pdf(
        env.context.launcher,
        browser,
        page,
        work,
        &target,
        env.cancel,
        &mut |pid| {
            reporter.stage(
                index,
                Stage::PrintingPdf,
                Some(pid),
                Some(ProcessKind::Browser),
            )
        },
    );
    match printed {
        Ok(()) => stats.outputs.push(OutputFile {
            kind: OutputKind::Pdf,
            path: display_path(&target),
        }),
        Err(PdfFailure::Cancelled) => return Err(Stop::Cancelled),
        Err(PdfFailure::Failed(detail)) => warn(warning::PDF_FAILED, &detail),
    }
    Ok(())
}
