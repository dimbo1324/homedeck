use std::collections::HashMap;
use std::path::PathBuf;

use homedeck_core::CancellationToken;
use homedeck_transcribe::{Catalog, EngineBuild, HfFile, catalog};

use crate::check::validate_remote_layer;
use crate::download::{DownloadSpec, download_verified};
use crate::engine_install::install_engine;
use crate::net::{Fetcher, get_text};
use crate::sources::{CATALOG_URL_PREFIX, resolve_url};
use crate::util::{
    engine_item, is_revision, normalise_sha256, now_utc, path_io, sha256_text, tools_error,
};
use crate::{
    AppliedItem, ApplyEvent, ApplyPhase, ApplyReport, UpdateCheck, UpdateContext, UpdateError,
    UpdateSelection,
};
use homedeck_transcribe::InstalledFile;

/// What every item of one `apply` call works from.
pub(crate) struct Env<'a> {
    pub fetcher: &'a dyn Fetcher,
    pub ctx: &'a UpdateContext,
    pub catalog: &'a Catalog,
    pub check: &'a UpdateCheck,
    pub cancel: &'a CancellationToken,
}

enum Job {
    Engine(EngineBuild),
    File(String),
    Catalog,
}

impl Job {
    fn item(&self) -> String {
        match self {
            Job::Engine(build) => engine_item(*build),
            Job::File(id) => id.clone(),
            Job::Catalog => "catalog".to_string(),
        }
    }
}

/// Reports the progress of one item.
pub(crate) struct Progress<'a> {
    item: String,
    index: usize,
    total: usize,
    on_event: &'a (dyn Fn(ApplyEvent) + Sync),
}

impl Progress<'_> {
    pub(crate) fn phase(&self, phase: ApplyPhase, done: u64, total: Option<u64>) {
        self.send(phase, done, total, None);
    }

    pub(crate) fn downloading(&self) -> impl FnMut(u64, Option<u64>) + '_ {
        |done, total| self.phase(ApplyPhase::Downloading, done, total)
    }

    fn send(&self, phase: ApplyPhase, done: u64, total: Option<u64>, error: Option<String>) {
        (self.on_event)(ApplyEvent {
            item: self.item.clone(),
            index: self.index,
            total: self.total,
            phase,
            bytes_done: done,
            bytes_total: total,
            error,
        });
    }
}

pub(crate) fn apply_with(
    fetcher: &dyn Fetcher,
    ctx: &UpdateContext,
    check: &UpdateCheck,
    selection: &UpdateSelection,
    cancel: &CancellationToken,
    on_event: &(dyn Fn(ApplyEvent) + Sync),
) -> Result<ApplyReport, UpdateError> {
    let mut jobs: Vec<Job> = Vec::new();
    for build in &selection.engines {
        if !jobs
            .iter()
            .any(|job| matches!(job, Job::Engine(known) if known == build))
        {
            jobs.push(Job::Engine(*build));
        }
    }
    for id in &selection.files {
        if !jobs
            .iter()
            .any(|job| matches!(job, Job::File(known) if known == id))
        {
            jobs.push(Job::File(id.clone()));
        }
    }
    if selection.catalog {
        jobs.push(Job::Catalog);
    }

    let catalog = catalog::load(&ctx.layout);
    let env = Env {
        fetcher,
        ctx,
        catalog: &catalog,
        check,
        cancel,
    };
    let total = jobs.len();
    let mut archives: HashMap<String, PathBuf> = HashMap::new();
    let mut report = ApplyReport {
        items: Vec::new(),
        cancelled: false,
    };

    for (position, job) in jobs.iter().enumerate() {
        let progress = Progress {
            item: job.item(),
            index: position + 1,
            total,
            on_event,
        };
        let result = if cancel.is_cancelled() {
            Err(UpdateError::Cancelled)
        } else {
            match job {
                Job::Engine(build) => install_engine(&env, *build, &mut archives, &progress),
                Job::File(id) => install_file(&env, id, &progress),
                Job::Catalog => install_catalog(&env, &progress),
            }
        };
        match result {
            Ok(installed) => {
                progress.phase(ApplyPhase::Done, 0, None);
                report.items.push(AppliedItem {
                    item: progress.item.clone(),
                    ok: true,
                    installed: Some(installed),
                    error_code: None,
                    error: None,
                });
            }
            Err(error) => {
                let cancelled = matches!(error, UpdateError::Cancelled);
                let phase = if cancelled {
                    ApplyPhase::Cancelled
                } else {
                    ApplyPhase::Failed
                };
                progress.send(phase, 0, None, Some(error.to_string()));
                report.items.push(AppliedItem {
                    item: progress.item.clone(),
                    ok: false,
                    installed: None,
                    error_code: Some(error.code().to_string()),
                    error: Some(error.to_string()),
                });
                if cancelled {
                    report.cancelled = true;
                    break;
                }
            }
        }
    }

    for archive in archives.values() {
        let _ = std::fs::remove_file(archive);
    }
    Ok(report)
}

fn find_source(catalog: &Catalog, id: &str) -> Option<HfFile> {
    catalog
        .model(id)
        .map(|model| model.entry.source.clone())
        .or_else(|| {
            catalog
                .companions
                .iter()
                .find(|companion| companion.entry.id == id)
                .map(|companion| companion.entry.source.clone())
        })
}

fn install_file(env: &Env<'_>, id: &str, progress: &Progress<'_>) -> Result<String, UpdateError> {
    let (ctx, check) = (env.ctx, env.check);
    let not_in_check = || UpdateError::NotInCheck {
        item: id.to_string(),
    };
    let update = check
        .files
        .iter()
        .find(|update| update.id == id)
        .ok_or_else(not_in_check)?;
    let source = find_source(env.catalog, id).ok_or_else(|| UpdateError::BadMetadata {
        source_name: "the catalog".to_string(),
        reason: format!("{id} is no longer in it"),
    })?;
    if source.file != update.file {
        return Err(UpdateError::BadMetadata {
            source_name: "the catalog".to_string(),
            reason: format!("{id} names another file than the check did"),
        });
    }
    let sha256 = update
        .latest_sha256
        .as_deref()
        .and_then(normalise_sha256)
        .ok_or_else(|| UpdateError::NoChecksum {
            item: id.to_string(),
        })?;
    let revision = update
        .revision
        .as_deref()
        .filter(|revision| is_revision(revision))
        .ok_or_else(|| UpdateError::BadMetadata {
            source_name: source.repo.clone(),
            reason: "the check recorded no commit".to_string(),
        })?;

    let url = resolve_url(&source.repo, revision, &source.file);
    let part = ctx
        .layout
        .downloads_dir()
        .join(format!("{}.part", source.file));
    let spec = DownloadSpec {
        item: id,
        url: &url,
        part: &part,
        expected_sha256: &sha256,
        expected_size: update.size_bytes,
    };
    download_verified(env.fetcher, &spec, env.cancel, &mut progress.downloading())?;
    progress.phase(ApplyPhase::Verifying, 0, None);
    progress.phase(ApplyPhase::Installing, 0, None);
    place_verified_file(ctx, &source.file, &part, &sha256, revision)?;
    Ok(sha256)
}

fn place_verified_file(
    ctx: &UpdateContext,
    file: &str,
    part: &std::path::Path,
    sha256: &str,
    revision: &str,
) -> Result<(), UpdateError> {
    let layout = &ctx.layout;
    let target = layout.model_file(file);
    let previous_dir = layout.previous_models_dir();
    let previous_path = previous_dir.join(file);
    std::fs::create_dir_all(layout.models_dir())
        .map_err(|source| path_io("cannot create", &layout.models_dir(), source))?;

    let mut state = layout.read_install_state().map_err(tools_error)?;
    let old_entry = state.files.get(file).cloned();
    let old_len = std::fs::metadata(&target)
        .ok()
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len());

    if old_len.is_some() {
        std::fs::create_dir_all(&previous_dir)
            .map_err(|source| path_io("cannot create", &previous_dir, source))?;
        std::fs::rename(&target, &previous_path)
            .map_err(|source| path_io("cannot move aside", &target, source))?;
    }
    if let Err(source) = std::fs::rename(part, &target) {
        if old_len.is_some() {
            let _ = std::fs::rename(&previous_path, &target);
        }
        return Err(path_io("cannot install", &target, source));
    }
    let size = std::fs::metadata(&target)
        .map_err(|source| path_io("cannot read", &target, source))?
        .len();

    let relative_previous = format!("models/previous/{file}");
    let (previous, previous_sha256) = match (old_len, &old_entry) {
        (Some(len), entry) => (
            Some(relative_previous),
            entry
                .as_ref()
                .filter(|entry| entry.size_bytes == len)
                .map(|entry| entry.sha256.clone()),
        ),
        (None, Some(entry)) if previous_path.is_file() => {
            (entry.previous.clone(), entry.previous_sha256.clone())
        }
        (None, _) => (None, None),
    };
    state.files.insert(
        file.to_string(),
        InstalledFile {
            sha256: sha256.to_string(),
            size_bytes: size,
            revision: Some(revision.to_string()),
            installed_utc: now_utc(),
            previous,
            previous_sha256,
        },
    );
    layout.write_install_state(&state).map_err(tools_error)
}

fn install_catalog(env: &Env<'_>, progress: &Progress<'_>) -> Result<String, UpdateError> {
    let ctx = env.ctx;
    let expected = env
        .check
        .catalog
        .latest_sha256
        .as_deref()
        .and_then(normalise_sha256)
        .ok_or_else(|| UpdateError::NoChecksum {
            item: "catalog".to_string(),
        })?;
    let url = format!(
        "{CATALOG_URL_PREFIX}{}",
        homedeck_transcribe::CATALOG_REPO_PATH
    );
    progress.phase(ApplyPhase::Downloading, 0, None);
    let text = get_text(env.fetcher, &url)?;
    let actual = sha256_text(&text);
    if actual != expected {
        return Err(UpdateError::ChecksumMismatch {
            item: "catalog".to_string(),
            expected,
            actual,
        });
    }
    progress.phase(ApplyPhase::Verifying, 0, None);
    validate_remote_layer(&text).map_err(|reason| UpdateError::BadMetadata {
        source_name: "the remote catalog".to_string(),
        reason,
    })?;

    progress.phase(ApplyPhase::Installing, 0, None);
    let layout = &ctx.layout;
    let mut state = layout.read_install_state().map_err(tools_error)?;
    homedeck_transcribe::write_atomically(&layout.remote_catalog_file(), text.as_bytes())
        .map_err(tools_error)?;
    state.remote_catalog_sha256 = Some(actual.clone());
    layout.write_install_state(&state).map_err(tools_error)?;
    Ok(actual)
}
