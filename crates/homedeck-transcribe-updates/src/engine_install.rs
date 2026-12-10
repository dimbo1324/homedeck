use std::collections::{BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};

use homedeck_transcribe::{EngineAsset, EngineBuild, InstalledEngine, ToolsLayout, catalog};

use crate::apply::{Env, Progress};
use crate::download::{DownloadSpec, download_verified};
use crate::sources::{engine_download_url, tag_of};
use crate::unpack::{find_executable, make_executable, unpack_cancellable};
use crate::util::{
    build_name, compare_versions, engine_item, normalise_sha256, now_utc, path_io, tools_error,
    version_from_tag,
};
use crate::{ApplyPhase, UpdateError};

pub(crate) fn engine_dir_name(version: &str, build: EngineBuild) -> String {
    format!("crispasr-{version}-{}", build_name(build))
}

fn is_plain_name(text: &str) -> bool {
    !text.is_empty()
        && text != "."
        && text != ".."
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'+'))
}

pub(crate) fn install_engine(
    env: &Env<'_>,
    build: EngineBuild,
    archives: &mut HashMap<String, PathBuf>,
    progress: &Progress<'_>,
) -> Result<String, UpdateError> {
    let item = engine_item(build);
    let update = env
        .check
        .engines
        .iter()
        .find(|update| update.build == build)
        .ok_or_else(|| UpdateError::NotInCheck { item: item.clone() })?;
    let (Some(version), Some(asset_name)) = (&update.latest_version, &update.asset) else {
        return Err(UpdateError::NoAsset {
            asset: update.asset.clone().unwrap_or_default(),
            version: update.latest_version.clone().unwrap_or_default(),
        });
    };
    let version = version_from_tag(version);
    if !is_plain_name(&version) {
        return Err(UpdateError::BadMetadata {
            source_name: "the engine release".to_string(),
            reason: format!("{version:?} is not a usable version"),
        });
    }
    let sha256 = update
        .sha256
        .as_deref()
        .and_then(normalise_sha256)
        .ok_or_else(|| UpdateError::NoChecksum {
            item: asset_name.clone(),
        })?;

    let source = env
        .catalog
        .engine
        .as_ref()
        .ok_or_else(|| UpdateError::NoAsset {
            asset: asset_name.clone(),
            version: version.clone(),
        })?;
    let definition: EngineAsset =
        catalog::assets_for(source, env.ctx.platform.0, env.ctx.platform.1)
            .into_iter()
            .find(|asset| asset.build == build && &asset.asset == asset_name)
            .cloned()
            .ok_or_else(|| UpdateError::NoAsset {
                asset: asset_name.clone(),
                version: version.clone(),
            })?;

    let layout = &env.ctx.layout;
    let archive = match archives.get(asset_name) {
        Some(path) if path.is_file() => {
            progress.phase(ApplyPhase::Verifying, 0, None);
            path.clone()
        }
        _ => {
            let tag = tag_of(update.release_url.as_deref(), &version);
            let url = engine_download_url(&source.github_repo, &tag, asset_name);
            let part = layout.downloads_dir().join(format!("{asset_name}.part"));
            let spec = DownloadSpec {
                item: &item,
                url: &url,
                part: &part,
                expected_sha256: &sha256,
                expected_size: update.size_bytes,
            };
            download_verified(env.fetcher, &spec, env.cancel, &mut progress.downloading())?;
            progress.phase(ApplyPhase::Verifying, 0, None);
            let verified = layout.downloads_dir().join(asset_name);
            std::fs::rename(&part, &verified)
                .map_err(|source| path_io("cannot keep", &part, source))?;
            archives.insert(asset_name.clone(), verified.clone());
            verified
        }
    };

    let engines_dir = layout.engines_dir();
    std::fs::create_dir_all(&engines_dir)
        .map_err(|source| path_io("cannot create", &engines_dir, source))?;
    let dir_name = engine_dir_name(&version, build);
    let temporary = engines_dir.join(format!(".{dir_name}.tmp"));
    remove_dir_if_present(&temporary)?;
    std::fs::create_dir_all(&temporary)
        .map_err(|source| path_io("cannot create", &temporary, source))?;

    let unpacked = unpack_and_test(
        env,
        &item,
        &archive,
        &temporary,
        &definition,
        &version,
        progress,
    );
    let relative_executable = match unpacked {
        Ok(relative) => relative,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&temporary);
            return Err(error);
        }
    };

    progress.phase(ApplyPhase::Installing, 0, None);
    let final_dir = engines_dir.join(&dir_name);
    // A reinstall of the same version moves the old folder aside first and puts it back if
    // the new one cannot take its place, so a failed rename never leaves the install state
    // naming a folder that is gone.
    let aside = engines_dir.join(format!(".{dir_name}.old"));
    remove_dir_if_present(&aside)?;
    let had_old = final_dir.exists();
    if had_old {
        std::fs::rename(&final_dir, &aside).map_err(|source| {
            let _ = std::fs::remove_dir_all(&temporary);
            path_io("cannot move aside", &final_dir, source)
        })?;
    }
    if let Err(source) = std::fs::rename(&temporary, &final_dir) {
        let _ = std::fs::remove_dir_all(&temporary);
        if had_old {
            let _ = std::fs::rename(&aside, &final_dir);
        }
        return Err(path_io("cannot install", &final_dir, source));
    }

    let record = InstalledEngine {
        build,
        version: version.clone(),
        dir: format!("engines/{dir_name}"),
        executable: format!("engines/{dir_name}/{relative_executable}"),
        archive_sha256: sha256,
        installed_utc: now_utc(),
    };
    // The old folder stays aside until the new one is recorded: a state that cannot be
    // written puts it back, so a reinstall never loses the engine the state still names.
    if let Err(error) = record_installed(layout, record) {
        let _ = std::fs::remove_dir_all(&final_dir);
        if had_old {
            let _ = std::fs::rename(&aside, &final_dir);
        }
        return Err(error);
    }
    let _ = remove_dir_if_present(&aside);
    // The new engine is installed and recorded; failing to tidy older ones must not turn
    // that into a reported failure. They are tried again after the next install.
    let _ = remove_unused_engines(layout);
    Ok(version)
}

fn unpack_and_test(
    env: &Env<'_>,
    item: &str,
    archive: &Path,
    temporary: &Path,
    definition: &EngineAsset,
    version: &str,
    progress: &Progress<'_>,
) -> Result<String, UpdateError> {
    progress.phase(ApplyPhase::Extracting, 0, None);
    unpack_cancellable(item, archive, temporary, env.cancel)?;
    let executable =
        find_executable(temporary, &definition.executable).ok_or_else(|| UpdateError::Extract {
            item: item.to_string(),
            reason: format!("{} is not in the archive", definition.executable),
        })?;
    make_executable(&executable)
        .map_err(|source| path_io("cannot prepare", &executable, source))?;

    if env.cancel.is_cancelled() {
        return Err(UpdateError::Cancelled);
    }
    progress.phase(ApplyPhase::SmokeTest, 0, None);
    let reported = (env.ctx.smoke_test)(&executable, &definition.args).map_err(|reason| {
        UpdateError::SmokeTest {
            version: version.to_string(),
            reason,
        }
    })?;
    if compare_versions(&reported, version) != std::cmp::Ordering::Equal
        || version_from_tag(&reported).is_empty()
    {
        return Err(UpdateError::SmokeTest {
            version: version.to_string(),
            reason: format!("it reports version {reported:?}"),
        });
    }

    let relative = executable
        .strip_prefix(temporary)
        .map_err(|_| UpdateError::Extract {
            item: item.to_string(),
            reason: "the executable is outside the unpacked folder".to_string(),
        })?;
    Ok(relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/"))
}

fn remove_dir_if_present(path: &Path) -> Result<(), UpdateError> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(path_io("cannot remove", path, source)),
    }
}

fn record_installed(layout: &ToolsLayout, record: InstalledEngine) -> Result<(), UpdateError> {
    let mut state = layout.read_install_state().map_err(tools_error)?;
    let build = record.build;
    let version = record.version.clone();
    state
        .engines
        .retain(|engine| !(engine.build == build && engine.version == version));
    state.engines.push(record);
    if let Some(old) = state.current.get(&build).cloned()
        && old != version
    {
        state.previous.insert(build, old);
    }
    state.current.insert(build, version);
    layout.write_install_state(&state).map_err(tools_error)
}

/// The folder an install-state entry names, when it is one directly under `engines/`.
pub(crate) fn listed_dir(layout: &ToolsLayout, dir: &str) -> Option<PathBuf> {
    let mut parts = Path::new(dir).components();
    let (Some(Component::Normal(first)), Some(Component::Normal(second)), None) =
        (parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    (first == "engines" && !second.to_string_lossy().starts_with('.'))
        .then(|| layout.engines_dir().join(second))
}

/// Deletes engine folders the install state lists that are neither the current nor the
/// previous version of any build, then forgets them. A folder the state does not list is
/// never touched.
pub(crate) fn remove_unused_engines(layout: &ToolsLayout) -> Result<(), UpdateError> {
    let mut state = layout.read_install_state().map_err(tools_error)?;
    let keep: BTreeSet<(EngineBuild, String)> = state
        .current
        .iter()
        .chain(state.previous.iter())
        .map(|(build, version)| (*build, version.clone()))
        .collect();
    let mut remaining = Vec::new();
    let mut changed = false;
    for engine in std::mem::take(&mut state.engines) {
        if keep.contains(&(engine.build, engine.version.clone())) {
            remaining.push(engine);
            continue;
        }
        let removed = match listed_dir(layout, &engine.dir) {
            Some(path) => remove_dir_if_present(&path).is_ok(),
            None => true,
        };
        if removed {
            changed = true;
        } else {
            remaining.push(engine);
        }
    }
    state.engines = remaining;
    if changed {
        layout.write_install_state(&state).map_err(tools_error)?;
    }
    Ok(())
}
