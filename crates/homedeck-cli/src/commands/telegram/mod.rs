//! `homedeck telegram`: the collector from the command line.
//!
//! The collector is a blocking facade with one OS thread (Q69). A command that needs the
//! session — `login`, `logout`, `dialogs`, `run`, `recheck` — starts that facade for its own
//! duration; dropping it stops the collector and releases the archive lock, even on the way
//! out of an error. `library`, `status` and `import-chatimport` only touch settings, and
//! `trim`, `backfill`, `check` and `export-json` work on the archive under its lock without
//! connecting.
//!
//! Two processes must never use one authorization key at the same time: the archive lock
//! makes the second one refuse instead of corrupting MTProto's message numbering. When the
//! window already holds it, the command says so and exits with its own code.

mod account;
mod collect;
mod import;
mod upkeep;

#[cfg(test)]
mod tests;

use std::path::Path;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, select};
use homedeck_chats::archive_settings::{self, ActiveArchive, ArchiveKind};
use homedeck_chats::library::{self, Library};
use homedeck_chats::refs::display_ref;
use homedeck_chats::selector::{scan_archive, select_chat};
use homedeck_chats::{ChatsError, lock::ArchiveLock};
use homedeck_core::AppPaths;
use homedeck_telegram::{
    Level, RunState, ServiceConfig, ServiceEvent, ServiceStatus, TelegramError, TelegramService,
    credential, paths as telegram_paths, settings as telegram_settings,
};
use serde::Serialize;

use crate::cli::{TelegramArgs, TelegramCommand};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

/// How long a start may take before it is called slow. The engine's own connection runs
/// with its own timeouts; this is only the wait for the runtime to be up.
const READY_LIMIT: Duration = Duration::from_secs(30);

/// How often a waiting command looks at the collector's status.
const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// The exit code of a process a second Ctrl-C ends during a graceful stop (128 + SIGINT).
const REPEATED_INTERRUPT_EXIT_CODE: i32 = 130;

pub(crate) fn run(args: &TelegramArgs, format: Format) -> Result<Outcome> {
    let archive = args.archive.as_deref();
    match &args.command {
        TelegramCommand::Login => account::login(archive, format),
        TelegramCommand::Logout => account::logout(archive, format),
        TelegramCommand::Dialogs => account::dialogs(archive, format),
        TelegramCommand::Library(args) => account::library_command(args, format),
        TelegramCommand::Status => account::status(archive, format),
        TelegramCommand::Run(args) => collect::run(archive, args, format),
        TelegramCommand::Recheck(args) => collect::recheck(archive, args, format),
        TelegramCommand::Trim(args) => upkeep::trim(archive, args, format),
        TelegramCommand::Backfill(args) => upkeep::backfill(archive, args, format),
        TelegramCommand::Check(args) => upkeep::check(archive, args, format),
        TelegramCommand::ExportJson(args) => upkeep::export_json(archive, args, format),
        TelegramCommand::ImportChatimport(args) => import::import(args, format),
    }
}

pub(crate) fn paths() -> Result<AppPaths> {
    AppPaths::resolve().map_err(CliError::from)
}

/// The archive the settings point at, with `--archive` winning over them.
pub(crate) fn resolve_archive(
    paths: &AppPaths,
    named: Option<&Path>,
    for_writing: bool,
) -> Result<ActiveArchive> {
    let active = if let Some(folder) = named {
        ActiveArchive {
            root: super::resolve_project_root(folder)?,
            kind: ArchiveKind::Setting,
        }
    } else {
        let settings =
            archive_settings::load(paths.settings_dir()).map_err(CliError::from_display)?;
        let desktop = homedeck_core::desktop_dir().unwrap_or_default();
        archive_settings::active_archive(&settings, &desktop, paths.data_dir())
    };
    if for_writing && active.is_demo() {
        return Err(CliError::message(
            "the demo archive cannot be changed; choose a folder with --archive",
        ));
    }
    if for_writing && !active.root.is_dir() {
        return Err(CliError::message(format!(
            "there is no archive at {}; name a folder with --archive",
            active.root.display()
        )));
    }
    Ok(active)
}

fn load_library(paths: &AppPaths) -> Result<Library> {
    library::load_library(&telegram_paths::library_path(paths)).map_err(CliError::from_display)
}

/// The chat `selector` names, among the archive's chats and the library's entries.
fn select_archive_chat(root: &Path, library: &Library, selector: &str) -> Result<i64> {
    let chats = scan_archive(root).map_err(CliError::from_display)?;
    select_chat(&chats, Some(library), selector).map_err(CliError::from_display)
}

/// The archive, locked for this process. `None` when another process holds it.
pub(crate) fn lock_archive(root: &Path) -> Result<Option<ArchiveLock>> {
    match ArchiveLock::acquire(root) {
        Ok(lock) => Ok(Some(lock)),
        Err(ChatsError::Locked { .. }) => Ok(None),
        Err(error) => Err(CliError::from_display(error)),
    }
}

/// The window already collects: the archive lock is held by the same product, and a second
/// authorization under one key is what the lock exists to prevent.
pub(crate) fn busy(format: Format) -> Outcome {
    let text = "the archive is in use by the HomeDeck window. Do this in the window, or quit \
                it and try again.";
    if format.is_json() {
        output::note(
            serde_json::json!({
                "schema_version": output::JSON_SCHEMA_VERSION,
                "error": text,
                "code": "archive_busy",
            })
            .to_string(),
        );
    } else {
        output::note(format!("error: {text}"));
    }
    Outcome::Busy
}

fn not_signed_in() -> CliError {
    CliError::message("not signed in; run `homedeck telegram login` first")
}

fn unreachable() -> CliError {
    CliError::message("Telegram cannot be reached; check the connection and try again")
}

fn unexpected(state: RunState) -> CliError {
    CliError::message(format!(
        "the collector is in an unexpected state ({state:?})"
    ))
}

/// A started collector and the state it settled in: `Running` or `NeedLogin`.
struct Session {
    service: TelegramService,
    state: RunState,
}

/// Starts the collector for one command. `Ok(None)`: the window holds the archive.
fn open_session(
    paths: &AppPaths,
    archive: &ActiveArchive,
    events: Sender<ServiceEvent>,
) -> Result<Option<Session>> {
    let mut settings = telegram_settings::load(paths);
    if settings.telegram.api_id <= 0 {
        return Err(CliError::message(
            "api_id is not set; set it in the Telegram settings of the application",
        ));
    }
    let api_hash = credential::load_api_hash()
        .map_err(CliError::from_display)?
        .ok_or_else(|| {
            CliError::message(
                "api_hash is not stored; add it in the Telegram settings of the application",
            )
        })?;
    // Only for this process: what the settings file says stays as the person left it.
    settings.collector.enabled = true;
    let config = ServiceConfig::for_paths(paths, settings, archive.root.clone(), Some(api_hash));
    let service = match TelegramService::start(config, events) {
        Ok(service) => service,
        Err(TelegramError::ArchiveBusy) => return Ok(None),
        Err(error) => return Err(CliError::from_display(error)),
    };
    let started = Instant::now();
    loop {
        match service.status().state {
            RunState::Starting if started.elapsed() < READY_LIMIT => {
                std::thread::sleep(POLL_INTERVAL);
            }
            RunState::Starting => {
                return Err(CliError::message(
                    "the collector did not start in time; check the connection and try again",
                ));
            }
            RunState::Error => return Err(unreachable()),
            state @ (RunState::Running | RunState::Paused | RunState::NeedLogin) => {
                return Ok(Some(Session { service, state }));
            }
            other => return Err(unexpected(other)),
        }
    }
}

impl Session {
    fn require_signed_in(&self) -> Result<()> {
        match self.state {
            RunState::NeedLogin => Err(not_signed_in()),
            _ => Ok(()),
        }
    }
}

/// How a wait ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Done,
    Interrupted,
}

/// Prints the collector's events and waits until `done` holds, Ctrl-C is pressed, or the
/// collector stops being able to work.
fn watch(
    session: &Session,
    events: &Receiver<ServiceEvent>,
    interrupts: &Receiver<()>,
    mut done: impl FnMut(&ServiceStatus) -> bool,
) -> Result<Ending> {
    loop {
        select! {
            recv(events) -> event => {
                if let Ok(event) = event {
                    print_event(&event);
                }
            }
            recv(interrupts) -> _ => return Ok(Ending::Interrupted),
            default(POLL_INTERVAL) => {}
        }
        let status = session.service.status();
        match status.state {
            RunState::Error => return Err(unreachable()),
            RunState::NeedLogin => {
                return Err(CliError::message(
                    "the session ended; sign in again with `homedeck telegram login`",
                ));
            }
            _ if done(&status) => return Ok(Ending::Done),
            _ => {}
        }
    }
}

/// A second Ctrl-C while the collector flushes ends the process at once.
fn quit_on_second_interrupt(interrupts: Receiver<()>) {
    let _ = std::thread::Builder::new()
        .name("second-interrupt".to_string())
        .spawn(move || {
            if interrupts.recv().is_ok() {
                std::process::exit(REPEATED_INTERRUPT_EXIT_CODE);
            }
        });
}

fn print_event(event: &ServiceEvent) {
    let (level, place, chat_id, message) = match event {
        ServiceEvent::Log {
            level,
            component,
            chat_id,
            message,
        } => (*level, *component, *chat_id, message),
        ServiceEvent::Notification {
            level,
            chat_id,
            title,
            message,
        } => (*level, *title, *chat_id, message),
        _ => return,
    };
    let level = match level {
        Level::Info => "info",
        Level::Warning => "warning",
        Level::Error => "error",
    };
    let chat = chat_id.map(|id| format!(" {id}")).unwrap_or_default();
    output::note(format!("[{level}] {place}{chat}: {message}"));
}

/// One library entry as the commands show it: an invite hash only as its first characters.
#[derive(Debug, Serialize)]
struct LibraryLine {
    name: Option<String>,
    reference: String,
    enabled: bool,
}

fn library_lines(library: &Library) -> Vec<LibraryLine> {
    library
        .entries
        .iter()
        .map(|entry| LibraryLine {
            name: entry.name.clone(),
            reference: display_ref(&entry.reference, true),
            enabled: entry.enabled,
        })
        .collect()
}

fn print_library(heading: &str, lines: &[LibraryLine]) {
    let enabled = lines.iter().filter(|line| line.enabled).count();
    output::line(format!(
        "{heading}{} chat(s), {enabled} enabled",
        lines.len()
    ));
    for line in lines {
        output::line(format!(
            "  {}  {}{}",
            if line.enabled { '+' } else { '-' },
            line.reference,
            line.name
                .as_ref()
                .map(|name| format!("  {name}"))
                .unwrap_or_default()
        ));
    }
}

/// The chat a selector names, once the collector has looked the library up: a chat the
/// archive does not hold yet is found through its library entry's lookup.
fn select_collected_chat(
    root: &Path,
    library: &Library,
    status: &ServiceStatus,
    selector: &str,
) -> Result<i64> {
    match select_archive_chat(root, library, selector) {
        Ok(chat_id) => Ok(chat_id),
        Err(error) => library
            .find(selector)
            .and_then(|entry| {
                let shown = display_ref(&entry.reference, true);
                status
                    .library
                    .iter()
                    .find(|resolution| resolution.reference == shown)
                    .and_then(|resolution| resolution.chat_id)
            })
            .ok_or(error),
    }
}
