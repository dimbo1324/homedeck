//! The collector's front end: settings, the sign-in flow, collection control and
//! `chats.toml` edits.
//!
//! The account's own keys stay the user's: `api_id` is an ordinary number in
//! `telegram.json`, `api_hash` lives in the OS credential store and is written here, read
//! here, and never returned. A password for two-step verification is handed to the engine
//! and dropped with the call that carried it; the code is treated the same way. Nothing in
//! this module writes a phone number, a code, a password or an invitation hash to a log.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use homedeck_chats::library::{self, LibraryError};
use homedeck_chats::refs::display_ref;
use homedeck_core::AppPaths;
use homedeck_telegram::{
    CommandReply, LoginReply, RunState, SecretString, ServiceCommand, ServiceConfig, TelegramError,
    TelegramSettings, credential, paths as telegram_paths, settings as telegram_settings,
};
use tauri::{AppHandle, Runtime, State};

use super::blocking;
use super::host::{STOP_LIMIT, TelegramHost};
use crate::commands::knowledge::Places;
use crate::dto::{
    TelegramCollectorStatus, TelegramLibraryAction, TelegramLibraryEntry, TelegramLoginEvent,
    TelegramMediaSettings, TelegramSettingsView,
};
use crate::error::{CommandError, CommandResult, code};
use crate::state::AppState;

pub(super) fn paths() -> CommandResult<AppPaths> {
    AppPaths::resolve().map_err(|error| {
        CommandError::coded(
            code::NO_APP_DIRECTORIES,
            format!("cannot find the application's folders: {error}"),
        )
    })
}

/// What the module shows of the account. The hash is read once to tell "none stored" apart
/// from "the store is unreachable", and is dropped before the answer leaves this function:
/// only booleans cross the IPC boundary.
pub fn settings_view(paths: &AppPaths) -> TelegramSettingsView {
    let settings = telegram_settings::load(paths);
    let (credential_store_ok, api_hash_stored) = match credential::load_api_hash() {
        Ok(hash) => (true, hash.is_some()),
        Err(_) => (false, false),
    };
    TelegramSettingsView {
        api_id: settings.telegram.api_id,
        api_hash_stored,
        credential_store_ok,
        collection_enabled: settings.collector.enabled,
        media: TelegramMediaSettings {
            enabled: settings.media.enabled,
            types: settings.media.types,
            max_file_mb: settings.media.max_file_mb,
        },
    }
}

/// What a stopped collector reports: without the account's keys the module has to offer
/// the sign-in wizard rather than a Start button that can only fail.
fn idle_state(paths: &AppPaths) -> RunState {
    let view = settings_view(paths);
    if view.api_id <= 0 || !view.api_hash_stored {
        RunState::NotConfigured
    } else {
        RunState::Stopped
    }
}

/// Where the collector writes. The demo archive belongs to homedeck, so collection into it
/// is refused rather than allowed to overwrite invented messages.
pub(super) fn archive_root() -> CommandResult<PathBuf> {
    let active = Places::resolve()?.active()?;
    if active.archive.is_demo() {
        return Err(CommandError::coded(
            code::NOT_AN_ARCHIVE,
            "the demo archive cannot receive collected messages; choose a folder",
        ));
    }
    Ok(active.archive.root)
}

fn login_reply(reply: CommandReply) -> CommandResult<TelegramLoginEvent> {
    match reply {
        CommandReply::Login(reply) => Ok(login_event(reply)),
        _ => Err(CommandError::new("the engine answered with something else")),
    }
}

fn login_event(reply: LoginReply) -> TelegramLoginEvent {
    let step = match reply.step {
        homedeck_telegram::LoginStep::NeedPhone => "need_phone",
        homedeck_telegram::LoginStep::NeedCode => "need_code",
        homedeck_telegram::LoginStep::NeedPassword => "need_password",
        homedeck_telegram::LoginStep::Authorized => "authorized",
    };
    TelegramLoginEvent {
        step: step.to_string(),
        problem: reply.problem.map(str::to_string),
        wait_seconds: reply.wait_seconds,
    }
}

/// Starts the collector with the settings as they are on disk. Called at launch when
/// collection is on; a person who has not switched it on gets a quiet start.
pub fn ensure_started<R: Runtime>(
    app: &AppHandle<R>,
    host: &TelegramHost,
    paths: &AppPaths,
) -> CommandResult<()> {
    if host.is_running() {
        return Ok(());
    }
    let settings = telegram_settings::load(paths);
    if !settings.collector.enabled {
        return Ok(());
    }
    start_with(app, host, settings, paths)
}

/// Starts the runtime with the account's keys, after the engine's own validation.
fn start_with<R: Runtime>(
    app: &AppHandle<R>,
    host: &TelegramHost,
    settings: TelegramSettings,
    paths: &AppPaths,
) -> CommandResult<()> {
    if settings.telegram.api_id <= 0 {
        return Err(CommandError::coded(
            code::TELEGRAM_NOT_CONFIGURED,
            "api_id is not set",
        ));
    }
    let api_hash = match credential::load_api_hash() {
        Ok(Some(hash)) => hash,
        Ok(None) => {
            return Err(CommandError::coded(
                code::TELEGRAM_CREDENTIALS,
                "api_hash is not stored",
            ));
        }
        Err(error) => return Err(CommandError::from(error)),
    };
    let archive = archive_root()?;
    host.start(
        app,
        ServiceConfig::for_paths(paths, settings, archive, Some(api_hash)),
    )
}

/// Starts the runtime for the sign-in wizard, which needs a live service even when
/// collection is switched off. The engine refuses to run otherwise, so it is given a copy
/// with collection on; that copy is never written back, and the wizard stops the service as
/// soon as the account is signed in (see [`stop_after_login`]).
fn start_for_login<R: Runtime>(
    app: &AppHandle<R>,
    host: &TelegramHost,
    paths: &AppPaths,
) -> CommandResult<()> {
    if host.is_running() {
        return Ok(());
    }
    let mut settings = telegram_settings::load(paths);
    settings.collector.enabled = true;
    start_with(app, host, settings, paths)
}

/// Signing in is not collection: when the settings say collection is off, the runtime that
/// carried the wizard is stopped and releases the archive.
fn stop_after_login(host: &TelegramHost, paths: &AppPaths) -> CommandResult<()> {
    if telegram_settings::load(paths).collector.enabled {
        return Ok(());
    }
    host.stop(STOP_LIMIT);
    Ok(())
}

fn library_entries(paths: &AppPaths) -> CommandResult<Vec<TelegramLibraryEntry>> {
    let library =
        library::load_library(&telegram_paths::library_path(paths)).map_err(CommandError::new)?;
    Ok(library
        .entries
        .iter()
        .enumerate()
        .map(|(index, entry)| TelegramLibraryEntry {
            index,
            reference: display_ref(&entry.reference, true),
            name: entry.name.clone(),
            enabled: entry.enabled,
        })
        .collect())
}

fn reference_error(error: LibraryError) -> CommandError {
    CommandError::coded(code::BAD_TELEGRAM_LINK, error)
}

/// The current snapshot of the collector.
#[tauri::command]
pub async fn telegram_collector_status(
    state: State<'_, AppState>,
) -> CommandResult<TelegramCollectorStatus> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<TelegramCollectorStatus> {
        if !host.is_running() {
            host.set_idle(idle_state(&paths()?));
        }
        Ok(host.status())
    })
    .await
}

/// The settings file and whether the account's secret half is stored.
#[tauri::command]
pub async fn telegram_load_settings() -> CommandResult<TelegramSettingsView> {
    blocking(|| -> CommandResult<TelegramSettingsView> { Ok(settings_view(&paths()?)) }).await
}

/// Writes the account's own `api_id` (from my.telegram.org) and leaves the rest of the file
/// as it is.
#[tauri::command]
pub async fn telegram_set_api_id(api_id: i64) -> CommandResult<TelegramSettingsView> {
    blocking(move || -> CommandResult<TelegramSettingsView> {
        let paths = paths()?;
        let mut settings = telegram_settings::load(&paths);
        if api_id < 0 {
            return Err(CommandError::coded(
                code::TELEGRAM_SETTINGS_INVALID,
                "api_id must not be negative",
            ));
        }
        settings.telegram.api_id = api_id;
        telegram_settings::save(&paths, &settings)?;
        Ok(settings_view(&paths))
    })
    .await
}

/// Stores `api_hash` in the OS credential store. The value is never echoed back.
#[tauri::command]
pub async fn telegram_set_api_hash(api_hash: String) -> CommandResult<TelegramSettingsView> {
    blocking(move || -> CommandResult<TelegramSettingsView> {
        let value = api_hash.trim();
        if value.is_empty() {
            return Err(CommandError::coded(
                code::TELEGRAM_CREDENTIALS,
                "api_hash must not be empty",
            ));
        }
        credential::store_api_hash(value)?;
        Ok(settings_view(&paths()?))
    })
    .await
}

/// Removes the stored `api_hash`.
#[tauri::command]
pub async fn telegram_clear_api_hash() -> CommandResult<TelegramSettingsView> {
    blocking(|| -> CommandResult<TelegramSettingsView> {
        credential::clear_api_hash()?;
        Ok(settings_view(&paths()?))
    })
    .await
}

/// Asks Telegram to send a sign-in code to `phone`.
#[tauri::command]
pub async fn telegram_login_start<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    phone: String,
) -> CommandResult<TelegramLoginEvent> {
    let phone = phone.trim().to_string();
    if phone.is_empty() {
        return Err(CommandError::coded(
            code::TELEGRAM_NOT_CONFIGURED,
            "the phone number must not be empty",
        ));
    }
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<TelegramLoginEvent> {
        let paths = paths()?;
        start_for_login(&app, &host, &paths)?;
        let event = login_reply(host.command(ServiceCommand::LoginStart { phone })?)?;
        if event.step == "authorized" {
            stop_after_login(&host, &paths)?;
        }
        Ok(event)
    })
    .await
}

/// Submits the code Telegram sent.
#[tauri::command]
pub async fn telegram_login_code(
    state: State<'_, AppState>,
    code: String,
) -> CommandResult<TelegramLoginEvent> {
    let code = code.trim().to_string();
    if code.is_empty() {
        return Err(CommandError::coded(
            code::TELEGRAM_NOT_CONFIGURED,
            "the code must not be empty",
        ));
    }
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<TelegramLoginEvent> {
        let paths = paths()?;
        let event = login_reply(host.command(ServiceCommand::LoginCode { code })?)?;
        if event.step == "authorized" {
            stop_after_login(&host, &paths)?;
        }
        Ok(event)
    })
    .await
}

/// Submits the two-step verification password. It is dropped with this call.
#[tauri::command]
pub async fn telegram_login_password(
    state: State<'_, AppState>,
    password: String,
) -> CommandResult<TelegramLoginEvent> {
    if password.is_empty() {
        return Err(CommandError::coded(
            code::TELEGRAM_NOT_CONFIGURED,
            "the password must not be empty",
        ));
    }
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<TelegramLoginEvent> {
        let paths = paths()?;
        let event = login_reply(host.command(ServiceCommand::LoginPassword {
            password: SecretString::new(password),
        })?)?;
        if event.step == "authorized" {
            stop_after_login(&host, &paths)?;
        }
        Ok(event)
    })
    .await
}

/// Ends the session on Telegram's side, deletes it here and stops the collector.
#[tauri::command]
pub async fn telegram_logout<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> CommandResult<TelegramCollectorStatus> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<TelegramCollectorStatus> {
        let paths = paths()?;
        let session = telegram_paths::session_path(&paths);
        if !host.is_running() && !session.exists() {
            host.set_idle(idle_state(&paths));
            return Ok(host.status());
        }
        if !host.is_running() {
            // Without the keys or the network Telegram cannot be told; the local session is
            // still removed below, which is what signing out on this computer means.
            let _told_telegram = start_for_login(&app, &host, &paths);
        }
        let ended = match host.wait_ready(STOP_LIMIT) {
            RunState::Running | RunState::Paused => {
                host.command(ServiceCommand::Logout).map(|_| ())
            }
            _ => Ok(()),
        };
        host.stop(STOP_LIMIT);
        let store = homedeck_telegram::session::RusqliteSession::open(&session, None)
            .map_err(|error| CommandError::from(TelegramError::from(error)))?;
        store
            .erase()
            .map_err(|error| CommandError::from(TelegramError::from(error)))?;
        ended?;
        host.set_idle(match idle_state(&paths) {
            RunState::Stopped => RunState::NeedLogin,
            other => other,
        });
        Ok(host.status())
    })
    .await
}

/// Turns collection on in the settings and starts the collector.
#[tauri::command]
pub async fn telegram_start_collection<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> CommandResult<TelegramCollectorStatus> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<TelegramCollectorStatus> {
        let paths = paths()?;
        if host.is_running() {
            return Ok(host.status());
        }
        let mut settings = telegram_settings::load(&paths);
        if !settings.collector.enabled {
            settings.collector.enabled = true;
            telegram_settings::save(&paths, &settings)?;
        }
        start_with(&app, &host, settings, &paths)?;
        Ok(host.status())
    })
    .await
}

/// Stops the collector and switches collection off, so the next launch stays quiet.
#[tauri::command]
pub async fn telegram_stop_collection(
    state: State<'_, AppState>,
) -> CommandResult<TelegramCollectorStatus> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<TelegramCollectorStatus> {
        host.stop(STOP_LIMIT);
        let paths = paths()?;
        let mut settings = telegram_settings::load(&paths);
        if settings.collector.enabled {
            settings.collector.enabled = false;
            telegram_settings::save(&paths, &settings)?;
        }
        host.set_idle(idle_state(&paths));
        Ok(host.status())
    })
    .await
}

/// Pauses one chat, or every chat when `chat` is `None`.
#[tauri::command]
pub async fn telegram_pause_collection(
    state: State<'_, AppState>,
    chat: Option<i64>,
) -> CommandResult<TelegramCollectorStatus> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<TelegramCollectorStatus> {
        let _ = host.command(ServiceCommand::Pause { chat })?;
        Ok(host.status())
    })
    .await
}

/// Resumes one chat, or every chat when `chat` is `None`.
#[tauri::command]
pub async fn telegram_resume_collection(
    state: State<'_, AppState>,
    chat: Option<i64>,
) -> CommandResult<TelegramCollectorStatus> {
    let host = Arc::clone(&state.telegram);
    blocking(move || -> CommandResult<TelegramCollectorStatus> {
        let _ = host.command(ServiceCommand::Resume { chat })?;
        Ok(host.status())
    })
    .await
}

/// The chats in `chats.toml`, in file order. Invitation hashes are shown truncated.
#[tauri::command]
pub async fn telegram_library() -> CommandResult<Vec<TelegramLibraryEntry>> {
    blocking(|| -> CommandResult<Vec<TelegramLibraryEntry>> {
        let paths = paths()?;
        library_entries(&paths)
    })
    .await
}

/// Applies one edit to `chats.toml`, has a running collector reload it, and answers with the
/// whole library in file order. The edit receives the file's path.
fn edit_library(
    host: &TelegramHost,
    edit: impl FnOnce(&Path) -> CommandResult<()>,
) -> CommandResult<Vec<TelegramLibraryEntry>> {
    let paths = paths()?;
    edit(&telegram_paths::library_path(&paths))?;
    // A stopped collector reads the file when it starts; only a running one is told.
    let _ = host.command(ServiceCommand::ReloadLibrary);
    library_entries(&paths)
}

/// The reference of the entry at `index`: entries are edited by position, so the webview
/// never holds an invitation hash.
fn reference_at(path: &Path, index: usize) -> CommandResult<String> {
    let library = library::load_library(path).map_err(CommandError::new)?;
    library
        .entries
        .get(index)
        .map(|entry| entry.reference.clone())
        .ok_or_else(|| CommandError::coded(code::UNKNOWN_CHAT, "the library has no such entry"))
}

/// Adds a chat to `chats.toml` by reference (a link, `@name`, a number or a title).
#[tauri::command]
pub async fn telegram_library_add(
    state: State<'_, AppState>,
    reference: String,
    name: Option<String>,
) -> CommandResult<Vec<TelegramLibraryEntry>> {
    let host = Arc::clone(&state.telegram);
    blocking(move || {
        let reference = reference.trim();
        if reference.is_empty() {
            return Err(CommandError::coded(
                code::BAD_TELEGRAM_LINK,
                "the reference must not be empty",
            ));
        }
        let name = name
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        edit_library(&host, |path| {
            library::add_entry(path, reference, name).map_err(reference_error)
        })
    })
    .await
}

/// Switches one entry of the library on or off. Data of a switched-off chat stays on disk.
#[tauri::command]
pub async fn telegram_library_set_enabled(
    state: State<'_, AppState>,
    index: usize,
    action: TelegramLibraryAction,
) -> CommandResult<Vec<TelegramLibraryEntry>> {
    let host = Arc::clone(&state.telegram);
    blocking(move || {
        edit_library(&host, |path| {
            let reference = reference_at(path, index)?;
            let enabled = matches!(action, TelegramLibraryAction::Enable);
            library::set_enabled(path, &reference, enabled).map_err(CommandError::new)
        })
    })
    .await
}

/// Drops one entry from `chats.toml`. Messages already collected stay on disk.
#[tauri::command]
pub async fn telegram_library_remove(
    state: State<'_, AppState>,
    index: usize,
) -> CommandResult<Vec<TelegramLibraryEntry>> {
    let host = Arc::clone(&state.telegram);
    blocking(move || {
        edit_library(&host, |path| {
            let reference = reference_at(path, index)?;
            library::remove_entry(path, &reference).map_err(CommandError::new)
        })
    })
    .await
}
