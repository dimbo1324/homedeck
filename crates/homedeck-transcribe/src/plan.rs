use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use homedeck_core::time::UtcDateTime;
use homedeck_core::{CancellationToken, display_path};

use crate::context::Context;
use crate::discover::discover_with;
use crate::model::{
    CompanionRole, DiscoveredInput, FileOverride, JobPlan, MAX_PARALLEL, MemoryForecast,
    ModelEntry, OutputFormat, RunPlan, SpeakerMode, TranscribeOptions,
};
use crate::names::{plan_folders, sanitise};
use crate::process::SystemLauncher;
use crate::{Result, TranscribeError, warning};

pub(crate) struct PreparedJob {
    pub(crate) plan: JobPlan,
    pub(crate) source: PathBuf,
    pub(crate) file_name: String,
    pub(crate) base_name: String,
    pub(crate) folder: PathBuf,
    pub(crate) model: ModelEntry,
}

pub(crate) struct Prepared {
    pub(crate) plan: RunPlan,
    pub(crate) jobs: Vec<PreparedJob>,
    pub(crate) destination: PathBuf,
    pub(crate) vad: PathBuf,
    pub(crate) embedder: Option<PathBuf>,
}

/// What a run would do — which recordings, with which model, into which folders — without
/// doing it and without creating anything. Refuses exactly what [`crate::run`] refuses.
pub fn plan(
    options: &TranscribeOptions,
    model_preferences: &BTreeMap<String, String>,
) -> Result<RunPlan> {
    let launcher = SystemLauncher;
    let context = Context::detect(&launcher, options.tools_dir.as_deref())?;
    prepare(
        &context,
        options,
        model_preferences,
        &CancellationToken::new(),
    )
    .map(|prepared| prepared.plan)
}

pub(crate) fn valid_language(language: &str) -> bool {
    language.len() == 2 && language.bytes().all(|byte| byte.is_ascii_lowercase())
}

pub(crate) fn prepare(
    context: &Context<'_>,
    options: &TranscribeOptions,
    model_preferences: &BTreeMap<String, String>,
    cancel: &CancellationToken,
) -> Result<Prepared> {
    if options.inputs.is_empty() {
        return Err(TranscribeError::NoInputs);
    }
    for language in std::iter::once(&options.language).chain(
        options
            .overrides
            .iter()
            .filter_map(|item| item.language.as_ref()),
    ) {
        if !valid_language(language) {
            return Err(TranscribeError::BadLanguage(language.clone()));
        }
    }
    if options.parallel == 0 || options.parallel > MAX_PARALLEL {
        return Err(TranscribeError::BadParallel {
            got: options.parallel,
            max: MAX_PARALLEL,
        });
    }
    let destination = check_destination(options.destination.as_deref())?;
    if let Some(file) = &options.hotwords_file
        && !file.is_file()
    {
        return Err(TranscribeError::HotwordsMissing(file.clone()));
    }
    let (_, ffprobe) = context.require_tools()?;
    let (vad, embedder) = companions(context, options.speakers)?;

    let overrides = override_map(&options.overrides);
    let track_of = |path: &str| {
        overrides
            .get(path)
            .and_then(|item| item.track)
            .unwrap_or(options.track)
    };
    let discovery = discover_with(
        context.launcher,
        &options.inputs,
        options.recursive,
        &track_of,
        Some(ffprobe),
        cancel,
    );
    if cancel.is_cancelled() {
        return Err(TranscribeError::Cancelled);
    }
    let (accepted, rejected): (Vec<DiscoveredInput>, Vec<DiscoveredInput>) = discovery
        .inputs
        .into_iter()
        .partition(|input| input.problem.is_none());

    let env = context.model_env();
    let mut chosen = Vec::new();
    for input in &accepted {
        let language = overrides
            .get(input.path.as_str())
            .and_then(|item| item.language.clone())
            .unwrap_or_else(|| options.language.clone());
        let track = track_of(&input.path);
        let model = env.choose(&language, options.model.as_deref(), model_preferences)?;
        chosen.push((language, track, model.entry.clone()));
    }

    let stems: Vec<String> = accepted
        .iter()
        .map(|input| {
            Path::new(&input.name).file_stem().map_or_else(
                || input.name.clone(),
                |stem| stem.to_string_lossy().into_owned(),
            )
        })
        .collect();
    let folders = plan_folders(&destination, &stems, UtcDateTime::now(), &|path| {
        path.exists()
    });
    refuse_source_overwrites(&accepted, &folders.jobs, &stems, &options.formats)?;

    let cpus = context.host.logical_cpus.max(1);
    let threads_per_job = options
        .threads_per_job
        .filter(|threads| *threads > 0)
        .unwrap_or_else(|| (cpus / options.parallel).max(1));

    let forecast = forecast(context, &chosen, options.parallel);
    let mut warnings = Vec::new();
    if !forecast.fits {
        warnings.push(warning::LOW_MEMORY.to_string());
    }
    if options.hotwords_file.is_some() && chosen.iter().any(|(_, _, model)| !model.hotwords) {
        warnings.push(warning::HOTWORDS_IGNORED.to_string());
    }
    if options.formats.contains(&OutputFormat::Pdf) && context.host.browser.is_none() {
        warnings.push(warning::PDF_NO_BROWSER.to_string());
    }

    let jobs: Vec<PreparedJob> = accepted
        .iter()
        .zip(chosen)
        .zip(&folders.jobs)
        .zip(&stems)
        .enumerate()
        .map(
            |(index, (((input, (language, track, model)), folder), stem))| PreparedJob {
                plan: JobPlan {
                    job: index,
                    source: input.path.clone(),
                    name: input.name.clone(),
                    output_folder: display_path(folder),
                    size_bytes: input.size_bytes,
                    duration_secs: input.duration_secs,
                    language,
                    track,
                    model_id: model.id.clone(),
                    model_title: model.title.clone(),
                },
                source: PathBuf::from(&input.path),
                file_name: input.name.clone(),
                base_name: sanitise(stem),
                folder: folder.clone(),
                model,
            },
        )
        .collect();

    let plan = RunPlan {
        batch_folder: folders.batch.as_deref().map(display_path),
        jobs: jobs.iter().map(|job| job.plan.clone()).collect(),
        rejected,
        forecast,
        threads_per_job,
        warnings,
    };
    Ok(Prepared {
        plan,
        jobs,
        destination,
        vad,
        embedder,
    })
}

fn override_map(overrides: &[FileOverride]) -> HashMap<String, &FileOverride> {
    overrides
        .iter()
        .map(|item| {
            let real = std::fs::canonicalize(&item.path).unwrap_or_else(|_| item.path.clone());
            (display_path(&real), item)
        })
        .collect()
}

fn check_destination(destination: Option<&Path>) -> Result<PathBuf> {
    let path = destination
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or(TranscribeError::NoDestination)?;
    let refuse = |reason: &str| TranscribeError::Destination {
        path: path.to_path_buf(),
        reason: reason.to_string(),
    };
    if !path.is_absolute() {
        return Err(refuse("it must be an absolute path"));
    }
    if path.exists() {
        return if path.is_dir() {
            Ok(path.to_path_buf())
        } else {
            Err(refuse("it is not a folder"))
        };
    }
    match path.ancestors().skip(1).find(|ancestor| ancestor.exists()) {
        Some(ancestor) if ancestor.is_dir() => Ok(path.to_path_buf()),
        Some(_) => Err(refuse("a part of the path is not a folder")),
        None => Err(refuse("no part of the path exists")),
    }
}

fn companions(context: &Context<'_>, speakers: SpeakerMode) -> Result<(PathBuf, Option<PathBuf>)> {
    let find = |role: CompanionRole| -> Result<PathBuf> {
        let path = match context.catalog.companion(role) {
            Some(companion) => context.layout.model_file(&companion.entry.source.file),
            None => context.layout.models_dir(),
        };
        if path.is_file() {
            Ok(path)
        } else {
            Err(TranscribeError::CompanionMissing(path))
        }
    };
    let vad = find(CompanionRole::Vad)?;
    let embedder = if speakers == SpeakerMode::Off {
        None
    } else {
        Some(find(CompanionRole::SpeakerEmbedder)?)
    };
    Ok((vad, embedder))
}

fn refuse_source_overwrites(
    accepted: &[DiscoveredInput],
    folders: &[PathBuf],
    stems: &[String],
    formats: &std::collections::BTreeSet<OutputFormat>,
) -> Result<()> {
    let sources: Vec<String> = accepted
        .iter()
        .map(|input| input.path.to_lowercase())
        .collect();
    for (folder, stem) in folders.iter().zip(stems) {
        let base = sanitise(stem);
        let mut names = vec![format!("{base}.transcribe.log")];
        for format in formats {
            let extension = match format {
                OutputFormat::Markdown => "md",
                OutputFormat::Text => "txt",
                OutputFormat::Pdf => "pdf",
                OutputFormat::Json => "json",
            };
            names.push(format!("{base}.{extension}"));
        }
        for name in names {
            let output = display_path(&folder.join(name)).to_lowercase();
            if sources.contains(&output) {
                return Err(TranscribeError::Destination {
                    path: folder.clone(),
                    reason: "a result file would replace a recording".to_string(),
                });
            }
        }
    }
    Ok(())
}

fn forecast(
    context: &Context<'_>,
    chosen: &[(String, u32, ModelEntry)],
    parallel: u32,
) -> MemoryForecast {
    let heaviest = chosen
        .iter()
        .map(|(_, _, model)| u64::from(model.approx_ram_mb))
        .max()
        .unwrap_or(0);
    let concurrent = u64::from(parallel).min(chosen.len() as u64);
    let needed_bytes = heaviest * concurrent * 1024 * 1024;
    MemoryForecast {
        needed_bytes,
        available_bytes: context.host.available_memory,
        total_bytes: context.host.total_memory,
        fits: context
            .host
            .available_memory
            .is_none_or(|available| needed_bytes <= available),
    }
}

#[cfg(test)]
mod tests {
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
}
