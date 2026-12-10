use std::cmp::Ordering;
use std::collections::HashMap;

use homedeck_core::CancellationToken;
use homedeck_transcribe::catalog;
use homedeck_transcribe::{
    Catalog, CatalogLayer, CompanionRole, HfFile, InstallState, InstalledFile,
};

use crate::net::{Fetcher, get_text};
use crate::sources::{
    CATALOG_URL_PREFIX, Release, RepoInfo, fetch_author_models, fetch_release, fetch_repo,
};
use crate::util::{
    compare_versions, normalise_sha256, now_utc, path_io, sha256_file, sha256_text, tools_error,
};
use crate::{
    CatalogUpdate, EngineUpdate, FileKind, FileUpdate, ItemState, NewsItem, NewsKind, UpdateCheck,
    UpdateContext, UpdateError,
};

#[derive(Default)]
struct Tally {
    attempts: usize,
    failures: usize,
    first: Option<UpdateError>,
}

impl Tally {
    /// Counts one source. Cancellation passes through as an error; any other failure is
    /// kept as the text the item carries.
    fn settle<T>(
        &mut self,
        result: Result<T, UpdateError>,
    ) -> Result<Result<T, String>, UpdateError> {
        self.attempts += 1;
        match result {
            Ok(value) => Ok(Ok(value)),
            Err(UpdateError::Cancelled) => Err(UpdateError::Cancelled),
            Err(error) => {
                self.failures += 1;
                let message = error.to_string();
                self.first.get_or_insert(error);
                Ok(Err(message))
            }
        }
    }
}

fn ensure_running(cancel: &CancellationToken) -> Result<(), UpdateError> {
    if cancel.is_cancelled() {
        Err(UpdateError::Cancelled)
    } else {
        Ok(())
    }
}

pub(crate) fn check_with(
    fetcher: &dyn Fetcher,
    ctx: &UpdateContext,
    cancel: &CancellationToken,
) -> Result<UpdateCheck, UpdateError> {
    let catalog = catalog::load(&ctx.layout);
    let mut state = ctx.layout.read_install_state().map_err(tools_error)?;
    let mut tally = Tally::default();

    let (engines, release) = check_engines(fetcher, ctx, &catalog, &state, cancel, &mut tally)?;

    let mut hashed = Vec::new();
    let files = check_files(
        fetcher,
        ctx,
        &catalog,
        &mut state,
        &mut hashed,
        cancel,
        &mut tally,
    );
    record_hashes(ctx, &hashed)?;
    let files = files?;

    let catalog_update = check_catalog(fetcher, ctx, &catalog, &state, cancel, &mut tally)?;
    let (news, news_errors) = check_news(
        fetcher,
        &catalog,
        &engines,
        release.as_ref(),
        cancel,
        &mut tally,
    )?;

    if tally.attempts > 0
        && tally.failures == tally.attempts
        && let Some(error) = tally.first
    {
        return Err(error);
    }

    Ok(UpdateCheck {
        checked_utc: now_utc(),
        engines,
        files,
        catalog: catalog_update,
        news,
        news_errors,
    })
}

fn engine_state(installed: Option<&str>, latest: &str) -> ItemState {
    match installed {
        None => ItemState::NotInstalled,
        Some(installed) if compare_versions(latest, installed) == Ordering::Greater => {
            ItemState::UpdateAvailable
        }
        Some(_) => ItemState::UpToDate,
    }
}

fn check_engines(
    fetcher: &dyn Fetcher,
    ctx: &UpdateContext,
    catalog: &Catalog,
    state: &InstallState,
    cancel: &CancellationToken,
    tally: &mut Tally,
) -> Result<(Vec<EngineUpdate>, Option<Release>), UpdateError> {
    let Some(source) = &catalog.engine else {
        return Ok((Vec::new(), None));
    };
    let assets = catalog::assets_for(source, ctx.platform.0, ctx.platform.1);
    if assets.is_empty() {
        return Ok((Vec::new(), None));
    }
    ensure_running(cancel)?;
    let release = tally.settle(fetch_release(fetcher, &source.github_repo))?;

    let mut updates = Vec::new();
    for asset in assets {
        let installed = state
            .current
            .get(&asset.build)
            .cloned()
            .or_else(|| (ctx.installed_engine_version)(asset.build));
        let mut update = EngineUpdate {
            build: asset.build,
            state: ItemState::Unknown,
            installed_version: installed.clone(),
            latest_version: None,
            asset: Some(asset.asset.clone()),
            size_bytes: None,
            sha256: None,
            published_utc: None,
            release_url: None,
            error: None,
        };
        match &release {
            Err(message) => update.error = Some(message.clone()),
            Ok(release) => {
                update.latest_version = Some(release.version.clone());
                update.published_utc = release.published_utc.clone();
                update.release_url = release.html_url.clone();
                match release.asset(&asset.asset) {
                    None => {
                        update.error = Some(
                            UpdateError::NoAsset {
                                asset: asset.asset.clone(),
                                version: release.version.clone(),
                            }
                            .to_string(),
                        );
                    }
                    Some(found) => {
                        update.size_bytes = found.size;
                        update.sha256 = found.sha256;
                        if update.sha256.is_none() {
                            update.error = Some(
                                UpdateError::NoChecksum {
                                    item: found.name.to_string(),
                                }
                                .to_string(),
                            );
                        } else {
                            update.state = engine_state(installed.as_deref(), &release.version);
                        }
                    }
                }
            }
        }
        updates.push(update);
    }
    Ok((updates, release.ok()))
}

struct Wanted<'a> {
    id: &'a str,
    title: &'a str,
    kind: FileKind,
    role: Option<CompanionRole>,
    source: &'a HfFile,
    sha256: Option<&'a str>,
    size_bytes: Option<u64>,
}

fn wanted_files(catalog: &Catalog) -> Vec<Wanted<'_>> {
    let models = catalog.models.iter().map(|model| Wanted {
        id: &model.entry.id,
        title: &model.entry.title,
        kind: FileKind::Model,
        role: None,
        source: &model.entry.source,
        sha256: model.entry.sha256.as_deref(),
        size_bytes: model.entry.size_bytes,
    });
    let companions = catalog.companions.iter().map(|companion| Wanted {
        id: &companion.entry.id,
        title: &companion.entry.title,
        kind: FileKind::Companion,
        role: Some(companion.entry.role),
        source: &companion.entry.source,
        sha256: companion.entry.sha256.as_deref(),
        size_bytes: companion.entry.size_bytes,
    });
    models.chain(companions).collect()
}

fn check_files(
    fetcher: &dyn Fetcher,
    ctx: &UpdateContext,
    catalog: &Catalog,
    state: &mut InstallState,
    hashed: &mut Vec<(String, String, u64)>,
    cancel: &CancellationToken,
    tally: &mut Tally,
) -> Result<Vec<FileUpdate>, UpdateError> {
    type Key = (String, Option<String>);
    let mut repos: HashMap<Key, Result<RepoInfo, String>> = HashMap::new();
    let mut updates = Vec::new();

    for wanted in wanted_files(catalog) {
        ensure_running(cancel)?;
        let key: Key = (wanted.source.repo.clone(), wanted.source.revision.clone());
        if !repos.contains_key(&key) {
            let fetched = fetch_repo(fetcher, &key.0, key.1.as_deref());
            let settled = if crate::util::is_repo_id(&key.0) {
                tally.settle(fetched)?
            } else {
                Err(fetched.err().map_or_else(String::new, |e| e.to_string()))
            };
            repos.insert(key.clone(), settled);
        }

        let mut update = FileUpdate {
            id: wanted.id.to_string(),
            title: wanted.title.to_string(),
            kind: wanted.kind,
            role: wanted.role,
            file: wanted.source.file.clone(),
            state: ItemState::Unknown,
            installed_sha256: None,
            latest_sha256: None,
            size_bytes: wanted.size_bytes,
            revision: None,
            last_modified_utc: None,
            error: None,
        };
        let path = ctx.layout.model_file(&update.file);
        let on_disk = match std::fs::metadata(&path) {
            Ok(meta) if meta.is_file() => Some(meta.len()),
            Ok(_) => None,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(source) => return Err(path_io("cannot read", &path, source)),
        };

        match &repos[&key] {
            Err(message) => {
                update.error = Some(message.clone());
                update.installed_sha256 =
                    on_disk.and_then(|len| recorded_sha256(state, &update.file, len));
            }
            Ok(info) => {
                update.revision = Some(info.sha.clone());
                update.last_modified_utc = info.last_modified_utc.clone();
                let sibling = info.sibling(&update.file);
                update.size_bytes = sibling.and_then(|s| s.size).or(update.size_bytes);
                let latest = sibling
                    .and_then(|s| s.sha256.clone())
                    .or_else(|| wanted.sha256.and_then(normalise_sha256));
                if sibling.is_none() {
                    update.error = Some(
                        UpdateError::BadMetadata {
                            source_name: wanted.source.repo.clone(),
                            reason: format!("{} is not in the repository", update.file),
                        }
                        .to_string(),
                    );
                } else if latest.is_none() {
                    update.error = Some(
                        UpdateError::NoChecksum {
                            item: update.file.clone(),
                        }
                        .to_string(),
                    );
                }
                update.latest_sha256 = latest.clone();

                if let Some(len) = on_disk {
                    update.installed_sha256 = match recorded_sha256(state, &update.file, len) {
                        Some(sha) => Some(sha),
                        None => {
                            let sha = sha256_file(&path, cancel)?;
                            record_hash(state, &update.file, &sha, len);
                            hashed.push((update.file.clone(), sha.clone(), len));
                            Some(sha)
                        }
                    };
                }
                if update.error.is_none() {
                    update.state = match (&update.installed_sha256, &latest) {
                        (None, _) => ItemState::NotInstalled,
                        (Some(installed), Some(latest)) if installed == latest => {
                            ItemState::UpToDate
                        }
                        _ => ItemState::UpdateAvailable,
                    };
                }
            }
        }
        updates.push(update);
    }
    Ok(updates)
}

/// Saves the hashes this check computed into the install state as it is *now*, not as it
/// was when the check began: an install or rollback finished meanwhile (from another
/// process) keeps what it wrote, and a file it recorded since is left to its record.
fn record_hashes(ctx: &UpdateContext, hashed: &[(String, String, u64)]) -> Result<(), UpdateError> {
    if hashed.is_empty() {
        return Ok(());
    }
    let mut current = ctx.layout.read_install_state().map_err(tools_error)?;
    for (file, sha256, len) in hashed {
        if recorded_sha256(&current, file, *len).is_none() {
            record_hash(&mut current, file, sha256, *len);
        }
    }
    ctx.layout
        .write_install_state(&current)
        .map_err(tools_error)
}

fn recorded_sha256(state: &InstallState, file: &str, len: u64) -> Option<String> {
    state
        .files
        .get(file)
        .filter(|entry| entry.size_bytes == len)
        .map(|entry| entry.sha256.clone())
}

fn record_hash(state: &mut InstallState, file: &str, sha256: &str, len: u64) {
    let entry = state.files.entry(file.to_string());
    let installed_utc = now_utc();
    match entry {
        std::collections::btree_map::Entry::Occupied(mut occupied) => {
            let entry = occupied.get_mut();
            entry.sha256 = sha256.to_string();
            entry.size_bytes = len;
            entry.revision = None;
            entry.installed_utc = installed_utc;
        }
        std::collections::btree_map::Entry::Vacant(vacant) => {
            vacant.insert(InstalledFile {
                sha256: sha256.to_string(),
                size_bytes: len,
                revision: None,
                installed_utc,
                previous: None,
                previous_sha256: None,
            });
        }
    }
}

fn check_catalog(
    fetcher: &dyn Fetcher,
    ctx: &UpdateContext,
    catalog: &Catalog,
    state: &InstallState,
    cancel: &CancellationToken,
    tally: &mut Tally,
) -> Result<CatalogUpdate, UpdateError> {
    ensure_running(cancel)?;
    let mut update = CatalogUpdate {
        state: ItemState::Unknown,
        installed_sha256: state.remote_catalog_sha256.clone(),
        latest_sha256: None,
        added_models: Vec::new(),
        error: None,
    };
    let url = format!(
        "{CATALOG_URL_PREFIX}{}",
        homedeck_transcribe::CATALOG_REPO_PATH
    );
    let text = match tally.settle(get_text(fetcher, &url))? {
        Ok(text) => text,
        Err(message) => {
            update.error = Some(message);
            return Ok(update);
        }
    };
    let (file, merged) = match validate_remote_layer(&text) {
        Ok(parsed) => parsed,
        Err(reason) => {
            update.error = Some(
                UpdateError::BadMetadata {
                    source_name: "the remote catalog".to_string(),
                    reason,
                }
                .to_string(),
            );
            return Ok(update);
        }
    };
    let sha = sha256_text(&text);
    update.added_models = merged
        .models
        .iter()
        .map(|model| model.entry.id.clone())
        .filter(|id| catalog.model(id).is_none())
        .collect();
    let identical_to_built_in = state.remote_catalog_sha256.is_none()
        && !ctx.layout.remote_catalog_file().exists()
        && file == catalog::built_in();
    update.state =
        if state.remote_catalog_sha256.as_deref() == Some(sha.as_str()) || identical_to_built_in {
            ItemState::UpToDate
        } else {
            ItemState::UpdateAvailable
        };
    update.latest_sha256 = Some(sha);
    Ok(update)
}

/// The fetched remote layer parsed, and merged over the built-in one without losing an
/// entry.
pub(crate) fn validate_remote_layer(
    text: &str,
) -> Result<(homedeck_transcribe::CatalogFile, Catalog), String> {
    let file = catalog::parse_layer(text)?;
    let merged = catalog::merge(
        vec![
            (CatalogLayer::BuiltIn, catalog::built_in()),
            (CatalogLayer::Remote, file.clone()),
        ],
        Vec::new(),
    );
    if merged.problems.is_empty() {
        Ok((file, merged))
    } else {
        Err(merged.problems.join("; "))
    }
}

fn check_news(
    fetcher: &dyn Fetcher,
    catalog: &Catalog,
    engines: &[EngineUpdate],
    release: Option<&Release>,
    cancel: &CancellationToken,
    tally: &mut Tally,
) -> Result<(Vec<NewsItem>, Vec<String>), UpdateError> {
    let mut news = Vec::new();
    let mut errors = Vec::new();

    if let Some(release) = release
        && engines
            .iter()
            .any(|engine| engine.state == ItemState::UpdateAvailable)
    {
        news.push(NewsItem {
            kind: NewsKind::EngineRelease,
            title: format!("CrispASR {}", release.version),
            url: release
                .html_url
                .clone()
                .unwrap_or_else(|| format!("https://github.com/{}/releases/latest", release.repo)),
            published_utc: release.published_utc.clone(),
        });
    }

    let named: Vec<String> = catalog
        .models
        .iter()
        .map(|model| model.entry.source.repo.to_ascii_lowercase())
        .chain(
            catalog
                .companions
                .iter()
                .map(|companion| companion.entry.source.repo.to_ascii_lowercase()),
        )
        .collect();
    let mut listed: Vec<String> = Vec::new();

    for author in &catalog.watch.hf_authors {
        ensure_running(cancel)?;
        match tally.settle(fetch_author_models(fetcher, author))? {
            Err(message) => errors.push(format!("{author}: {message}")),
            Ok(models) => {
                for model in models {
                    let lowered = model.id.to_ascii_lowercase();
                    if !lowered.contains("gguf")
                        || !model.speech_recognition
                        || named.contains(&lowered)
                        || listed.contains(&lowered)
                    {
                        continue;
                    }
                    listed.push(lowered);
                    news.push(NewsItem {
                        kind: NewsKind::ModelRepository,
                        title: model.id.clone(),
                        url: format!("https://huggingface.co/{}", model.id),
                        published_utc: model.published_utc,
                    });
                }
            }
        }
    }
    Ok((news, errors))
}
