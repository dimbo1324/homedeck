use std::collections::BTreeMap;
use std::time::Instant;

use homedeck_core::time::UtcDateTime;
use homedeck_core::{CancellationToken, display_path};

use crate::choice::speaks;
use crate::context::Context;
use crate::documents::Transcript;
use crate::engine::{EngineEnd, EngineJob, run_engine};
use crate::media::extract_spec;
use crate::model::{
    CatalogModel, CompanionRole, CompareEvent, CompareOptions, CompareReport, CompareResult,
    SpeakerMode,
};
use crate::plan::valid_language;
use crate::process::SystemLauncher;
use crate::{Result, TranscribeError, code};

/// A fragment of one recording through several models, without telling speakers apart, so
/// the person can see which model reads their kind of speech best. The fragment is cut
/// once and every model reads the same audio.
pub fn compare(
    options: &CompareOptions,
    model_preferences: &BTreeMap<String, String>,
    cancel: &CancellationToken,
    on_event: &(dyn Fn(CompareEvent) + Sync),
) -> Result<CompareReport> {
    let launcher = SystemLauncher;
    let context = Context::detect(&launcher, options.tools_dir.as_deref())?;
    compare_with(&context, options, model_preferences, cancel, on_event)
}

struct WorkDir(std::path::PathBuf);

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn compare_with(
    context: &Context<'_>,
    options: &CompareOptions,
    model_preferences: &BTreeMap<String, String>,
    cancel: &CancellationToken,
    on_event: &(dyn Fn(CompareEvent) + Sync),
) -> Result<CompareReport> {
    if !valid_language(&options.language) {
        return Err(TranscribeError::BadLanguage(options.language.clone()));
    }
    if !options.input.is_file() {
        return Err(TranscribeError::NoInputs);
    }
    let (ffmpeg, _) = context.require_tools()?;
    let vad = context
        .catalog
        .companion(CompanionRole::Vad)
        .map(|companion| context.layout.model_file(&companion.entry.source.file))
        .filter(|path| path.is_file())
        .ok_or_else(|| TranscribeError::CompanionMissing(context.layout.models_dir()))?;
    let models = models_to_compare(context, options, model_preferences)?;
    context
        .layout
        .sweep_stale_work(crate::layout::STALE_WORK_AGE);

    let work = WorkDir(context.layout.work_dir().join(format!(
        "{}-{}-compare",
        UtcDateTime::now().format_compact(),
        std::process::id()
    )));
    std::fs::create_dir_all(&work.0).map_err(|source| TranscribeError::Io {
        context: format!("cannot create {}", work.0.display()),
        source,
    })?;
    let wav = work.0.join("fragment.wav");
    let extraction = extract_spec(
        ffmpeg,
        &options.input,
        options.track,
        &wav,
        Some((options.start_secs, options.fragment_secs)),
        options.clean_audio,
    );
    let extracted = context
        .launcher
        .run(&extraction, cancel, &mut |_| {}, &mut |_| {})
        .map_err(|source| TranscribeError::Io {
            context: "cannot start ffmpeg".to_string(),
            source,
        })?;
    let input = display_path(&options.input);
    let mut report = CompareReport {
        input,
        language: options.language.clone(),
        start_secs: options.start_secs,
        fragment_secs: options.fragment_secs,
        results: Vec::new(),
        cancelled: false,
    };
    if extracted.cancelled {
        report.cancelled = true;
        return Ok(report);
    }
    if !extracted.succeeded() || !wav.is_file() {
        return Err(TranscribeError::Io {
            context: format!(
                "cannot extract audio track {} of {}",
                options.track,
                options.input.display()
            ),
            source: std::io::Error::other("ffmpeg failed"),
        });
    }

    let threads = context.host.logical_cpus.max(1);
    let total = models.len();
    for (index, model) in models.iter().enumerate() {
        if cancel.is_cancelled() {
            report.cancelled = true;
            break;
        }
        on_event(CompareEvent::Started {
            index,
            total,
            model_id: model.entry.id.clone(),
        });
        let model_path = context.layout.model_file(&model.entry.source.file);
        let out_base = work.0.join(format!("result-{index}"));
        let engine_job = EngineJob {
            backend: &model.entry.backend,
            model: &model_path,
            wav: &wav,
            out_base: &out_base,
            language: &options.language,
            threads,
            vad: &vad,
            speech: options.speech_detection,
            speakers: SpeakerMode::Off,
            embedder: None,
            hotwords: None,
            duration_secs: Some(f64::from(options.fragment_secs)),
            device: options.device,
        };
        let started = Instant::now();
        let end = run_engine(
            context.launcher,
            &context.engines,
            &engine_job,
            cancel,
            &mut std::io::sink(),
            &mut |_| {},
        );
        let elapsed_secs = started.elapsed().as_secs_f64();
        let mut result = CompareResult {
            model_id: model.entry.id.clone(),
            model_title: model.entry.title.clone(),
            ok: false,
            elapsed_secs,
            speed: None,
            text: String::new(),
            segments: 0,
            error_code: None,
            error: None,
        };
        match end {
            EngineEnd::Cancelled => {
                report.cancelled = true;
                break;
            }
            EngineEnd::Failed { code, message } => {
                result.error_code = Some(code.to_string());
                result.error = Some(message);
            }
            EngineEnd::Finished { .. } => match read_result(&out_base) {
                Ok(transcript) => {
                    result.ok = true;
                    result.speed = (elapsed_secs > 0.0)
                        .then(|| f64::from(options.fragment_secs) / elapsed_secs);
                    result.segments = transcript.segments.len();
                    result.text = transcript.timed_lines();
                }
                Err(message) => {
                    result.error_code = Some(code::BAD_ENGINE_OUTPUT.to_string());
                    result.error = Some(message);
                }
            },
        }
        report.results.push(result.clone());
        on_event(CompareEvent::Finished {
            index,
            total,
            result,
        });
    }
    Ok(report)
}

fn read_result(out_base: &std::path::Path) -> std::result::Result<Transcript, String> {
    let text = std::fs::read_to_string(out_base.with_extension("json"))
        .map_err(|error| format!("the engine wrote no result: {error}"))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("the engine's result is not valid JSON: {error}"))?;
    if !value.is_object() {
        return Err("the engine's result is not a JSON object".to_string());
    }
    Ok(Transcript::from_crispasr(&value))
}

fn models_to_compare<'a>(
    context: &'a Context<'_>,
    options: &CompareOptions,
    model_preferences: &BTreeMap<String, String>,
) -> Result<Vec<&'a CatalogModel>> {
    let env = context.model_env();
    let models: Vec<&CatalogModel> = if options.models.is_empty() {
        context
            .catalog
            .models
            .iter()
            .filter(|model| speaks(model, &options.language) && env.problem(model).is_none())
            .collect()
    } else {
        options
            .models
            .iter()
            .map(|id| env.choose(&options.language, Some(id), model_preferences))
            .collect::<Result<_>>()?
    };
    if models.is_empty() {
        return Err(TranscribeError::NoModelForLanguage(
            options.language.clone(),
        ));
    }
    Ok(models)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::Duration;

    use super::*;
    use crate::context::fixtures::{context, tools};
    use crate::testing::FakeLauncher;

    fn input(dir: &std::path::Path) -> PathBuf {
        let path = dir.join("meeting.mp4");
        std::fs::write(&path, b"x").unwrap();
        path
    }

    fn options(path: PathBuf) -> CompareOptions {
        CompareOptions {
            input: path,
            language: "ru".to_string(),
            start_secs: 30,
            fragment_secs: 20,
            ..CompareOptions::default()
        }
    }

    #[test]
    fn every_installed_model_that_speaks_the_language_is_run_on_one_fragment() {
        let tools = tools(&["gigaam", "cohere", "whisper"]);
        let work = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::default();
        let context = context(&tools, &launcher);
        let events = Mutex::new(Vec::new());
        let report = compare_with(
            &context,
            &options(input(work.path())),
            &BTreeMap::new(),
            &CancellationToken::new(),
            &|event| events.lock().unwrap().push(event),
        )
        .unwrap();

        let ids: Vec<_> = report
            .results
            .iter()
            .map(|result| result.model_id.as_str())
            .collect();
        assert_eq!(ids, ["gigaam", "whisper"]);
        assert!(
            report
                .results
                .iter()
                .all(|result| result.ok && result.segments == 2)
        );
        assert_eq!(
            report.results[0].text,
            "[00:00:00] Привет.\n[00:00:02] Как дела?"
        );
        assert!(report.results[0].speed.is_some());
        assert!(!report.cancelled);

        let events = events.into_inner().unwrap();
        assert_eq!(events.len(), 4);
        assert!(
            matches!(&events[0], CompareEvent::Started { index: 0, total: 2, model_id } if model_id == "gigaam")
        );
        assert!(matches!(
            &events[1],
            CompareEvent::Finished { index: 0, .. }
        ));

        let extractions = launcher.commands_of("ffmpeg");
        assert_eq!(extractions.len(), 1);
        assert!(extractions[0].contains("-ss 30 -t 20"));
        let engines: Vec<_> = launcher
            .commands_of("")
            .into_iter()
            .filter(|command| command.contains("--backend"))
            .collect();
        assert_eq!(engines.len(), 2);
        assert!(engines.iter().all(|command| !command.contains("--diarize")));
        let work_dir = tools.dir.path().join("work");
        assert!(!work_dir.exists() || std::fs::read_dir(work_dir).unwrap().next().is_none());
    }

    #[test]
    fn named_models_are_validated_and_a_failing_one_is_reported_not_fatal() {
        let tools = tools(&["gigaam", "whisper"]);
        let work = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher {
            gpu_exit: 1,
            cpu_exit: 1,
            ..FakeLauncher::default()
        };
        let context = context(&tools, &launcher);
        let mut chosen = options(input(work.path()));
        chosen.models = vec!["whisper".to_string()];
        let report = compare_with(
            &context,
            &chosen,
            &BTreeMap::new(),
            &CancellationToken::new(),
            &|_| {},
        )
        .unwrap();
        assert_eq!(report.results.len(), 1);
        assert!(!report.results[0].ok);
        assert_eq!(
            report.results[0].error_code.as_deref(),
            Some(code::ENGINE_FAILED)
        );

        chosen.models = vec!["cohere".to_string()];
        chosen.language = "en".to_string();
        let error = compare_with(
            &context,
            &chosen,
            &BTreeMap::new(),
            &CancellationToken::new(),
            &|_| {},
        )
        .unwrap_err();
        assert!(matches!(error, TranscribeError::ModelNotInstalled(_)));
    }

    #[test]
    fn refusals() {
        let tools = tools(&["gigaam"]);
        let work = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher::default();
        let context = context(&tools, &launcher);
        let none = CancellationToken::new();
        let mut chosen = options(input(work.path()));
        chosen.language = "RU".to_string();
        assert!(matches!(
            compare_with(&context, &chosen, &BTreeMap::new(), &none, &|_| {}),
            Err(TranscribeError::BadLanguage(_))
        ));
        chosen.language = "ja".to_string();
        assert!(matches!(
            compare_with(&context, &chosen, &BTreeMap::new(), &none, &|_| {}),
            Err(TranscribeError::NoModelForLanguage(_))
        ));
        chosen.language = "ru".to_string();
        chosen.input = work.path().join("missing.mp4");
        assert!(matches!(
            compare_with(&context, &chosen, &BTreeMap::new(), &none, &|_| {}),
            Err(TranscribeError::NoInputs)
        ));
    }

    #[test]
    fn cancelling_stops_the_comparison_and_cleans_up() {
        let tools = tools(&["gigaam", "whisper"]);
        let work = tempfile::tempdir().unwrap();
        let launcher = FakeLauncher {
            engine_hold: Duration::from_secs(30),
            ..FakeLauncher::default()
        };
        let context = context(&tools, &launcher);
        let cancel = CancellationToken::new();
        let began = Instant::now();
        let report = compare_with(
            &context,
            &options(input(work.path())),
            &BTreeMap::new(),
            &cancel,
            &|event| {
                if matches!(event, CompareEvent::Started { .. }) {
                    cancel.cancel();
                }
            },
        )
        .unwrap();
        assert!(report.cancelled);
        assert!(report.results.is_empty());
        assert!(began.elapsed() < Duration::from_secs(10));
        let work_dir = tools.dir.path().join("work");
        assert!(!work_dir.exists() || std::fs::read_dir(work_dir).unwrap().next().is_none());
    }
}

#[cfg(test)]
mod extra_tests;
