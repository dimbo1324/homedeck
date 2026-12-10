//! Module "Transcription" (Q68): recordings to text through `homedeck-transcribe`, and
//! the engine, models and catalog kept current through `homedeck-transcribe-updates`.
//!
//! The same shape as the inventory: a start command registers the run in
//! [`AppState::runs`] and returns its id while a background thread works; events carry
//! the run id; exactly one finished event ends every run, a panic included. The module
//! does one thing at a time ([`crate::state::TranscribeActivity`]). Only the update
//! commands reach the network, and only because a person pressed a button.

pub mod compare;
pub mod run;
pub mod updates;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use homedeck_core::{AppPaths, CancellationToken};
use homedeck_transcribe::{
    Discovery, RunPlan, ToolsStatus, TranscribeOptions, TranscribeSettings, settings,
};
use tauri::{AppHandle, Manager, Runtime};

use super::blocking;
use super::destinations::choose_save_dir;
use crate::error::{CommandError, CommandResult, code};

pub use compare::{spawn_comparison, start_model_comparison};
pub use run::{cancel_transcribe_run, folder_to_reveal, spawn_transcription, start_transcription};
pub use updates::{
    add_local_transcribe_model, check_transcribe_updates, remove_local_transcribe_model,
    rollback_transcribe_component, start_transcribe_update,
};

pub const EVENT: &str = "transcribe:event";
pub const RESOURCES_EVENT: &str = "transcribe:resources";
pub const FINISHED_EVENT: &str = "transcribe:finished";
pub const COMPARE_EVENT: &str = "transcribe:compare";
pub const COMPARE_FINISHED_EVENT: &str = "transcribe:compare-finished";
pub const UPDATE_EVENT: &str = "transcribe:update";
pub const UPDATE_FINISHED_EVENT: &str = "transcribe:update-finished";

const STOPPED_UNEXPECTEDLY: &str = "the transcription stopped unexpectedly";

fn app_paths() -> CommandResult<AppPaths> {
    AppPaths::resolve().map_err(|error| {
        CommandError::coded(
            code::NO_APP_DIRECTORIES,
            format!("cannot find the application's folders: {error}"),
        )
    })
}

fn load_settings() -> TranscribeSettings {
    AppPaths::resolve()
        .map(|paths| settings::load(&paths))
        .unwrap_or_default()
}

/// The tools folder a command should use: the one the screen names, else the saved
/// setting; `None` lets the crate resolve it from the environment.
fn tools_setting(given: Option<String>, settings: &TranscribeSettings) -> Option<PathBuf> {
    given
        .filter(|path| !path.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| settings.tools_dir.clone())
}

#[tauri::command]
pub async fn transcribe_load_settings() -> CommandResult<TranscribeSettings> {
    blocking(|| Ok::<_, CommandError>(load_settings())).await
}

#[tauri::command]
pub async fn transcribe_save_settings(settings: TranscribeSettings) -> CommandResult<()> {
    blocking(move || {
        validate_tools_dir(settings.tools_dir.as_deref())?;
        let paths = app_paths()?;
        settings::save(&paths, &settings).map_err(CommandError::from)
    })
    .await
}

/// The tools folder, catalog, engine, models and machine, read locally.
#[tauri::command]
pub async fn transcribe_status(tools_dir: Option<String>) -> CommandResult<ToolsStatus> {
    blocking(move || {
        let settings = load_settings();
        let setting = tools_setting(tools_dir, &settings);
        Ok::<_, CommandError>(homedeck_transcribe::status(
            setting.as_deref(),
            &settings.model_preferences,
        ))
    })
    .await
}

/// The recordings in what the person chose, each probed for length and audio tracks.
#[tauri::command]
pub async fn transcribe_discover(
    inputs: Vec<String>,
    recursive: bool,
    track: u32,
    tools_dir: Option<String>,
) -> CommandResult<Discovery> {
    blocking(move || {
        let settings = load_settings();
        let setting = tools_setting(tools_dir, &settings);
        let status = homedeck_transcribe::status(setting.as_deref(), &settings.model_preferences);
        let ffprobe = status.ffprobe.path.map(PathBuf::from);
        let inputs: Vec<PathBuf> = inputs.into_iter().map(PathBuf::from).collect();
        Ok::<_, CommandError>(homedeck_transcribe::discover(
            &inputs,
            recursive,
            track,
            ffprobe.as_deref(),
            &CancellationToken::new(),
        ))
    })
    .await
}

/// What a run with these options would do, without doing it.
#[tauri::command]
pub async fn transcribe_plan<R: Runtime>(
    app: AppHandle<R>,
    options: TranscribeOptions,
) -> CommandResult<RunPlan> {
    let options = with_defaults(&app, options)?;
    blocking(move || {
        let settings = load_settings();
        homedeck_transcribe::plan(&options, &settings.model_preferences).map_err(CommandError::from)
    })
    .await
}

/// Fills in the Desktop and the saved tools folder where the screen left them out, and
/// refuses a destination that is not absolute.
fn with_defaults<R: Runtime>(
    app: &AppHandle<R>,
    mut options: TranscribeOptions,
) -> CommandResult<TranscribeOptions> {
    if options.destination.is_none() {
        let resolver = app.path();
        options.destination = choose_save_dir(
            resolver.desktop_dir().ok(),
            homedeck_core::desktop_dir,
            resolver.home_dir().ok(),
        );
    }
    validate_destination(options.destination.as_deref())?;
    if options.tools_dir.is_none() {
        options.tools_dir = load_settings().tools_dir;
    }
    Ok(options)
}

/// A saved tools folder is where the updater writes engines and models: it must not
/// depend on the directory the application happened to start in.
pub fn validate_tools_dir(tools_dir: Option<&Path>) -> CommandResult<()> {
    match tools_dir {
        Some(path) if !path.is_absolute() => Err(CommandError::coded(
            code::NOT_ABSOLUTE,
            format!(
                "the tools folder must be an absolute path: {}",
                path.display()
            ),
        )),
        _ => Ok(()),
    }
}

pub fn validate_destination(destination: Option<&Path>) -> CommandResult<()> {
    match destination {
        Some(path) if !path.is_absolute() => Err(CommandError::coded(
            code::NOT_ABSOLUTE,
            format!(
                "the destination must be an absolute path: {}",
                path.display()
            ),
        )),
        Some(_) => Ok(()),
        None => Err(CommandError::coded(
            code::NO_DEFAULT_FOLDER,
            "cannot determine a folder to save the transcripts into",
        )),
    }
}

fn busy() -> CommandError {
    CommandError::coded(
        code::TRANSCRIBE_BUSY,
        "a transcription, a comparison or an update is already running",
    )
}

fn preferences() -> BTreeMap<String, String> {
    load_settings().model_preferences
}
