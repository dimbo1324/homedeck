use homedeck_core::CancellationToken;
use homedeck_transcribe::{EngineBuild, catalog};

use crate::engine_install::listed_dir;
use crate::util::{engine_item, now_utc, path_io, sha256_file, tools_error};
use crate::{RollbackTarget, UpdateContext, UpdateError};

pub(crate) fn rollback_with(
    ctx: &UpdateContext,
    target: &RollbackTarget,
) -> Result<(), UpdateError> {
    match target {
        RollbackTarget::Engine { build } => rollback_engine(ctx, *build),
        RollbackTarget::File { id } => rollback_file(ctx, id),
    }
}

fn rollback_engine(ctx: &UpdateContext, build: EngineBuild) -> Result<(), UpdateError> {
    let nothing = || UpdateError::NothingToRollBack {
        item: engine_item(build),
    };
    let layout = &ctx.layout;
    let mut state = layout.read_install_state().map_err(tools_error)?;
    let previous = state.previous.get(&build).cloned().ok_or_else(nothing)?;
    let kept = state
        .engines
        .iter()
        .find(|engine| engine.build == build && engine.version == previous)
        .ok_or_else(nothing)?;
    let present = listed_dir(layout, &kept.dir).is_some_and(|dir| dir.is_dir());
    if !present {
        return Err(nothing());
    }
    match state.current.insert(build, previous) {
        Some(replaced) => {
            state.previous.insert(build, replaced);
        }
        None => {
            state.previous.remove(&build);
        }
    }
    layout.write_install_state(&state).map_err(tools_error)
}

fn rollback_file(ctx: &UpdateContext, id: &str) -> Result<(), UpdateError> {
    let nothing = || UpdateError::NothingToRollBack {
        item: id.to_string(),
    };
    let layout = &ctx.layout;
    let catalog = catalog::load(layout);
    let file = catalog
        .model(id)
        .map(|model| model.entry.source.file.clone())
        .or_else(|| {
            catalog
                .companions
                .iter()
                .find(|companion| companion.entry.id == id)
                .map(|companion| companion.entry.source.file.clone())
        })
        .ok_or_else(nothing)?;

    let mut state = layout.read_install_state().map_err(tools_error)?;
    let entry = state.files.get(&file).cloned().ok_or_else(nothing)?;
    let target = layout.model_file(&file);
    let previous_dir = layout.previous_models_dir();
    let previous_path = previous_dir.join(&file);
    if entry.previous.is_none() || !previous_path.is_file() {
        return Err(nothing());
    }

    let previous_sha = match &entry.previous_sha256 {
        Some(sha) => sha.clone(),
        None => sha256_file(&previous_path, &CancellationToken::new())?,
    };
    let current_len = std::fs::metadata(&target)
        .ok()
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len());
    let swap = previous_dir.join(format!(".{file}.swap"));

    if current_len.is_some() {
        std::fs::rename(&target, &swap)
            .map_err(|source| path_io("cannot move aside", &target, source))?;
    }
    if let Err(source) = std::fs::rename(&previous_path, &target) {
        if current_len.is_some() {
            let _ = std::fs::rename(&swap, &target);
        }
        return Err(path_io("cannot restore", &target, source));
    }
    if current_len.is_some() {
        std::fs::rename(&swap, &previous_path)
            .map_err(|source| path_io("cannot keep", &previous_path, source))?;
    }

    let size = std::fs::metadata(&target)
        .map_err(|source| path_io("cannot read", &target, source))?
        .len();
    let replaced_sha = current_len
        .filter(|len| *len == entry.size_bytes)
        .map(|_| entry.sha256.clone());
    let entry = homedeck_transcribe::InstalledFile {
        sha256: previous_sha,
        size_bytes: size,
        revision: None,
        installed_utc: now_utc(),
        previous: current_len.map(|_| format!("models/previous/{file}")),
        previous_sha256: replaced_sha,
    };
    state.files.insert(file, entry);
    layout.write_install_state(&state).map_err(tools_error)
}
