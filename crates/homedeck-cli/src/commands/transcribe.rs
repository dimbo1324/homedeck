//! `homedeck transcribe` — recordings to text through `homedeck-transcribe`, and the
//! engine, models and catalog kept current through `homedeck-transcribe-updates`.
//!
//! `run` and `status` are local. `updates` is the one subcommand that reaches the
//! network (invariant I1's second exception, Q68), and only GitHub and Hugging Face.
//! Progress goes to stderr; with `--json` the result is the only thing on stdout.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use homedeck_core::AppPaths;
use homedeck_transcribe::{
    Device, DocumentLanguage, EngineBuild, JobStatus, OutputFormat, SpeakerMode, SpeechDetection,
    Stage, ToolsLayout, TranscribeEvent, TranscribeOptions, TranscribeReport, TranscribeSettings,
};
use homedeck_transcribe_updates::{
    ItemState, RollbackTarget, UpdateCheck, UpdateContext, UpdateSelection,
};
use serde::Serialize;

use crate::cli::{
    DocumentLanguageArg, SpeechDetectionArg, TranscribeArgs, TranscribeCommand, TranscribeFormat,
    TranscribeRollbackArgs, TranscribeRunArgs, TranscribeToolsArgs, TranscribeUpdatesArgs,
};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

pub(crate) fn run(args: &TranscribeArgs, format: Format) -> Result<Outcome> {
    match &args.command {
        TranscribeCommand::Run(run_args) => transcribe(run_args, format),
        TranscribeCommand::Status(tools) => status(tools, format),
        TranscribeCommand::Updates(updates_args) => updates(updates_args, format),
        TranscribeCommand::Rollback(rollback_args) => rollback(rollback_args, format),
    }
}

fn saved_settings() -> TranscribeSettings {
    AppPaths::resolve()
        .map(|paths| homedeck_transcribe::settings::load(&paths))
        .unwrap_or_default()
}

fn tools_setting(given: Option<&Path>, settings: &TranscribeSettings) -> Option<PathBuf> {
    given
        .map(Path::to_path_buf)
        .or_else(|| settings.tools_dir.clone())
}

pub(crate) fn options_from(
    args: &TranscribeRunArgs,
    settings: &TranscribeSettings,
) -> Result<TranscribeOptions> {
    let destination = match &args.out {
        Some(out) => out.clone(),
        None => homedeck_core::desktop_dir().ok_or_else(|| {
            CliError::message("no destination: the Desktop could not be found, name one with --out")
        })?,
    };
    let destination = if destination.is_absolute() {
        destination
    } else {
        std::env::current_dir()
            .map_err(CliError::from_display)?
            .join(destination)
    };
    let speakers = if args.no_speakers {
        SpeakerMode::Off
    } else if let Some(count) = args.speakers {
        SpeakerMode::Exact { count }
    } else {
        SpeakerMode::Auto {
            max: args
                .max_speakers
                .unwrap_or(homedeck_transcribe::DEFAULT_MAX_SPEAKERS),
        }
    };
    let formats: BTreeSet<OutputFormat> = if args.formats.is_empty() {
        OutputFormat::ALL.into_iter().collect()
    } else {
        args.formats
            .iter()
            .map(|format| match format {
                TranscribeFormat::Md => OutputFormat::Markdown,
                TranscribeFormat::Txt => OutputFormat::Text,
                TranscribeFormat::Pdf => OutputFormat::Pdf,
                TranscribeFormat::Json => OutputFormat::Json,
            })
            .collect()
    };
    Ok(TranscribeOptions {
        inputs: args.paths.clone(),
        recursive: !args.no_recursive,
        language: args.language.trim().to_lowercase(),
        overrides: Vec::new(),
        model: args.model.clone(),
        speakers,
        track: args.track,
        hotwords_file: args.hotwords.clone(),
        speech_detection: match args.speech {
            SpeechDetectionArg::Off => SpeechDetection::Off,
            SpeechDetectionArg::Sensitive => SpeechDetection::Sensitive,
            SpeechDetectionArg::Standard => SpeechDetection::Standard,
            SpeechDetectionArg::Strict => SpeechDetection::Strict,
        },
        clean_audio: args.clean_audio,
        device: if args.cpu { Device::Cpu } else { Device::Auto },
        formats,
        document_language: match args.document_language {
            DocumentLanguageArg::En => DocumentLanguage::En,
            DocumentLanguageArg::Ru => DocumentLanguage::Ru,
        },
        destination: Some(destination),
        parallel: args.jobs,
        threads_per_job: args.threads,
        tools_dir: tools_setting(args.tools.as_deref(), settings),
    })
}

#[derive(Debug, Serialize)]
struct RunPayload<'a> {
    result: &'a TranscribeReport,
}

fn transcribe(args: &TranscribeRunArgs, format: Format) -> Result<Outcome> {
    let settings = saved_settings();
    let options = options_from(args, &settings)?;
    if args.dry_run {
        let plan = homedeck_transcribe::plan(&options, &settings.model_preferences)?;
        if format.is_json() {
            output::emit_json("transcribe_plan", &plan)?;
        } else {
            for job in &plan.jobs {
                output::line(format!(
                    "{} -> {} ({}, {})",
                    job.source, job.output_folder, job.language, job.model_title
                ));
            }
            for rejected in &plan.rejected {
                output::line(format!("skipped: {}", rejected.path));
            }
        }
        return Ok(Outcome::Success);
    }

    let names: Mutex<BTreeMap<usize, String>> = Mutex::default();
    let total: Mutex<usize> = Mutex::new(0);
    let cancel = super::interrupt::cancelled_by_signals();
    let report =
        homedeck_transcribe::run(&options, &settings.model_preferences, &cancel, &|event| {
            note_event(&event, &names, &total)
        })?;

    if format.is_json() {
        output::emit_json("transcribe", RunPayload { result: &report })?;
    } else {
        print_report(&report);
    }
    let complete = !report.cancelled && report.jobs.iter().all(|job| job.status == JobStatus::Done);
    Ok(if complete {
        Outcome::Success
    } else {
        Outcome::Incomplete
    })
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn note_event(
    event: &TranscribeEvent,
    names: &Mutex<BTreeMap<usize, String>>,
    total: &Mutex<usize>,
) {
    match event {
        TranscribeEvent::Planned { plan } => {
            *lock(total) = plan.jobs.len();
            let mut names = lock(names);
            for job in &plan.jobs {
                names.insert(job.job, job.name.clone());
            }
            if let Some(batch) = &plan.batch_folder {
                output::note(format!("results in {batch}"));
            }
            for warning in &plan.warnings {
                output::note(format!("warning: {warning}"));
            }
        }
        TranscribeEvent::Stage { job, stage, .. } if *stage != Stage::Queued => {
            let name = lock(names).get(job).cloned().unwrap_or_default();
            output::note(format!(
                "[{}/{}] {name}: {}",
                job + 1,
                lock(total),
                stage_label(*stage)
            ));
        }
        TranscribeEvent::JobFinished { result } => {
            if let Some(error) = &result.error {
                output::note(format!("[{}] failed: {error}", result.job + 1));
            }
            for warning in &result.warnings {
                output::note(format!("[{}] warning: {warning}", result.job + 1));
            }
        }
        TranscribeEvent::Overall { overall } if overall.jobs_running > 0 => {
            let eta = overall
                .eta_secs
                .map_or(String::new(), |eta| format!(", about {} left", clock(eta)));
            output::note(format!("{:.0}% done{eta}", overall.done_percent));
        }
        _ => {}
    }
}

fn clock(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}

fn stage_label(stage: Stage) -> &'static str {
    match stage {
        Stage::Queued => "queued",
        Stage::ExtractingAudio => "extracting the audio",
        Stage::LoadingModel => "loading the model",
        Stage::DetectingSpeech => "detecting speech",
        Stage::Recognising => "recognising",
        Stage::SeparatingSpeakers => "telling speakers apart",
        Stage::RetryingOnCpu => "the GPU failed; repeating on the processor",
        Stage::WritingDocuments => "writing the documents",
        Stage::PrintingPdf => "printing the PDF",
        Stage::Done => "done",
        Stage::Failed => "failed",
        Stage::Skipped => "skipped",
        Stage::Cancelled => "cancelled",
    }
}

fn print_report(report: &TranscribeReport) {
    let done = report
        .jobs
        .iter()
        .filter(|job| job.status == JobStatus::Done)
        .count();
    output::line(format!(
        "Transcribed {done} of {} recordings{}.",
        report.jobs.len(),
        if report.cancelled { " (cancelled)" } else { "" }
    ));
    if let Some(batch) = &report.batch_folder {
        output::line(format!("Results: {batch}"));
    }
    for job in &report.jobs {
        if let Some(markdown) = job.outputs.first() {
            output::line(format!("  {}", markdown.path));
        }
    }
}

fn status(args: &TranscribeToolsArgs, format: Format) -> Result<Outcome> {
    let settings = saved_settings();
    let setting = tools_setting(args.tools.as_deref(), &settings);
    let status = homedeck_transcribe::status(setting.as_deref(), &settings.model_preferences);
    if format.is_json() {
        output::emit_json("transcribe_status", &status)?;
        return Ok(Outcome::Success);
    }
    output::line(format!("Tools folder: {}", status.tools_dir));
    for engine in &status.engines {
        output::line(format!(
            "Engine ({:?}): {}",
            engine.build,
            engine.version.as_deref().unwrap_or("not installed")
        ));
    }
    for model in &status.models {
        let state = if model.compatible {
            "ready"
        } else {
            model.problem.as_deref().unwrap_or("not usable")
        };
        output::line(format!("Model {}: {state}", model.title));
    }
    output::line(format!(
        "ffmpeg: {}",
        status.ffmpeg.version.as_deref().unwrap_or("not found")
    ));
    output::line(if status.ready {
        "Ready to transcribe."
    } else {
        "Not ready: see the lines above."
    });
    Ok(Outcome::Success)
}

fn context(tools: Option<&Path>) -> Result<UpdateContext> {
    let settings = saved_settings();
    let setting = tools_setting(tools, &settings);
    let (root, _) = homedeck_transcribe::resolve_tools_dir_from_env(setting.as_deref())
        .ok_or_else(|| CliError::message("cannot determine the transcription tools folder"))?;
    Ok(UpdateContext::for_installed_tools(ToolsLayout::new(root))?)
}

#[derive(Debug, Serialize)]
struct UpdatesPayload<'a> {
    check: &'a UpdateCheck,
    #[serde(skip_serializing_if = "Option::is_none")]
    applied: Option<&'a homedeck_transcribe_updates::ApplyReport>,
}

fn updates(args: &TranscribeUpdatesArgs, format: Format) -> Result<Outcome> {
    let context = context(args.tools.as_deref())?;
    let cancel = super::interrupt::cancelled_by_signals();
    output::note("asking GitHub and Hugging Face…");
    let check = homedeck_transcribe_updates::check(&context, &cancel)?;
    let pending =
        |state: ItemState| matches!(state, ItemState::UpdateAvailable | ItemState::NotInstalled);
    let selection = UpdateSelection {
        engines: check
            .engines
            .iter()
            .filter(|engine| pending(engine.state))
            .map(|engine| engine.build)
            .collect(),
        files: check
            .files
            .iter()
            .filter(|file| pending(file.state))
            .map(|file| file.id.clone())
            .collect(),
        catalog: check.catalog.state == ItemState::UpdateAvailable,
    };

    let applied = if args.apply {
        Some(homedeck_transcribe_updates::apply(
            &context,
            &check,
            &selection,
            &cancel,
            &|event| {
                if event.phase != homedeck_transcribe_updates::ApplyPhase::Downloading {
                    output::note(format!("{}: {:?}", event.item, event.phase));
                }
            },
        )?)
    } else {
        None
    };

    if format.is_json() {
        output::emit_json(
            "transcribe_updates",
            UpdatesPayload {
                check: &check,
                applied: applied.as_ref(),
            },
        )?;
    } else {
        print_check(&check);
        if let Some(applied) = &applied {
            for item in &applied.items {
                output::line(format!(
                    "{}: {}",
                    item.item,
                    if item.ok {
                        item.installed
                            .clone()
                            .unwrap_or_else(|| "installed".to_string())
                    } else {
                        item.error.clone().unwrap_or_else(|| "failed".to_string())
                    }
                ));
            }
        } else if !selection.engines.is_empty() || !selection.files.is_empty() || selection.catalog
        {
            output::line("Run again with --apply to install what is newer or missing.");
        }
    }
    let failed = applied
        .as_ref()
        .is_some_and(|report| report.cancelled || report.items.iter().any(|item| !item.ok));
    Ok(if failed {
        Outcome::Incomplete
    } else {
        Outcome::Success
    })
}

fn print_check(check: &UpdateCheck) {
    output::line(format!("Checked at {} (UTC)", check.checked_utc));
    for engine in &check.engines {
        output::line(format!(
            "Engine ({:?}): {} installed, {} published — {}",
            engine.build,
            engine.installed_version.as_deref().unwrap_or("none"),
            engine.latest_version.as_deref().unwrap_or("unknown"),
            state_label(engine.state)
        ));
    }
    for file in &check.files {
        output::line(format!("{}: {}", file.title, state_label(file.state)));
    }
    output::line(format!("Catalog: {}", state_label(check.catalog.state)));
    for news in &check.news {
        output::line(format!("New: {} — {}", news.title, news.url));
    }
}

fn state_label(state: ItemState) -> &'static str {
    match state {
        ItemState::UpToDate => "up to date",
        ItemState::UpdateAvailable => "update available",
        ItemState::NotInstalled => "not installed",
        ItemState::Unknown => "could not be checked",
    }
}

fn rollback(args: &TranscribeRollbackArgs, format: Format) -> Result<Outcome> {
    let context = context(args.tools.as_deref())?;
    let target = match args.target.as_str() {
        "engine-gpu" => RollbackTarget::Engine {
            build: EngineBuild::Gpu,
        },
        "engine-cpu" => RollbackTarget::Engine {
            build: EngineBuild::Cpu,
        },
        id => RollbackTarget::File { id: id.to_string() },
    };
    homedeck_transcribe_updates::rollback(&context, &target)?;
    if format.is_json() {
        output::emit_json("transcribe_rollback", &target)?;
    } else {
        output::line(format!("Rolled back {}.", args.target));
    }
    Ok(Outcome::Success)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn parse(args: &[&str]) -> TranscribeRunArgs {
        let cli = crate::cli::Cli::try_parse_from(
            ["homedeck", "transcribe", "run"].iter().chain(args.iter()),
        )
        .unwrap();
        match cli.command {
            crate::cli::Command::Transcribe(TranscribeArgs {
                command: TranscribeCommand::Run(run),
            }) => run,
            other => panic!("parsed as {other:?}"),
        }
    }

    #[test]
    fn options_carry_every_flag() {
        let out = std::env::temp_dir();
        let out_text = out.to_string_lossy().into_owned();
        let args = parse(&[
            "a.mp3",
            "folder",
            "-l",
            "RU",
            "--speakers",
            "3",
            "--cpu",
            "-j",
            "4",
            "--formats",
            "md,pdf",
            "--no-recursive",
            "--document-language",
            "ru",
            "--out",
            &out_text,
        ]);
        let options = options_from(&args, &TranscribeSettings::default()).unwrap();
        assert_eq!(
            options.inputs,
            [PathBuf::from("a.mp3"), PathBuf::from("folder")]
        );
        assert_eq!(options.language, "ru");
        assert_eq!(options.speakers, SpeakerMode::Exact { count: 3 });
        assert_eq!(options.device, Device::Cpu);
        assert_eq!(options.parallel, 4);
        assert_eq!(
            options.formats,
            [OutputFormat::Markdown, OutputFormat::Pdf]
                .into_iter()
                .collect()
        );
        assert!(!options.recursive);
        assert_eq!(options.document_language, DocumentLanguage::Ru);
        assert_eq!(options.destination, Some(out));
    }

    #[test]
    fn defaults_count_speakers_and_write_every_format() {
        let out = std::env::temp_dir().to_string_lossy().into_owned();
        let options = options_from(
            &parse(&["a.mp4", "-l", "en", "--out", &out]),
            &TranscribeSettings::default(),
        )
        .unwrap();
        assert_eq!(
            options.speakers,
            SpeakerMode::Auto {
                max: homedeck_transcribe::DEFAULT_MAX_SPEAKERS
            }
        );
        assert_eq!(options.formats.len(), 4);
        assert!(options.recursive);
        assert_eq!(options.parallel, 1);
        assert_eq!(options.device, Device::Auto);
    }

    #[test]
    fn speaker_flags_conflict() {
        let conflicting = crate::cli::Cli::try_parse_from([
            "homedeck",
            "transcribe",
            "run",
            "a.mp3",
            "-l",
            "ru",
            "--speakers",
            "2",
            "--no-speakers",
        ]);
        assert!(conflicting.is_err());
    }

    #[test]
    fn a_language_is_required() {
        assert!(
            crate::cli::Cli::try_parse_from(["homedeck", "transcribe", "run", "a.mp3"]).is_err()
        );
    }
}
