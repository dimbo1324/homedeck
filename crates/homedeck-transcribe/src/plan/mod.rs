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
mod tests;
