//! `homedeck telegram`: sign in, sign out, list the account's chats, and edit the library
//! of chats to collect.
//!
//! The collector itself is a blocking facade with one OS thread (Q69). A command that needs
//! the session — `login`, `logout`, `dialogs` — starts that facade for its own duration and
//! stops it before the process ends, so the archive lock is released even on the way out.
//! `library` and `status` only touch files and never connect.
//!
//! Two processes must never use one authorization key at the same time: the archive lock
//! makes the second one refuse instead of corrupting MTProto's message numbering. When the
//! window already holds it, the command says so and exits with its own code.

use std::io::{BufRead, IsTerminal};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossbeam_channel::unbounded;
use homedeck_chats::archive_settings::{self, ActiveArchive, ArchiveKind};
use homedeck_chats::library::{self, Library};
use homedeck_chats::refs::display_ref;
use homedeck_core::AppPaths;
use homedeck_telegram::{
    CommandReply, LoginReply, LoginStep, RunState, SecretString, ServiceCommand, ServiceConfig,
    TelegramError, TelegramService, credential, settings as telegram_settings,
};
use serde::Serialize;

use crate::cli::{
    TelegramArgs, TelegramCommand, TelegramLibraryAddArgs, TelegramLibraryArgs,
    TelegramLibraryChatArgs, TelegramLibraryCommand,
};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

/// How long a start may take before it is called slow. The engine's own connection runs
/// with its own timeouts; this is only the wait for the runtime to be up.
const READY_LIMIT: Duration = Duration::from_secs(30);

/// How long the facade is given to flush and release the archive on the way out.
const STOP_LIMIT: Duration = Duration::from_secs(5);

pub(crate) fn run(args: &TelegramArgs, format: Format) -> Result<Outcome> {
    let archive = args.archive.as_deref();
    match &args.command {
        TelegramCommand::Login => login(archive, format),
        TelegramCommand::Logout => logout(archive, format),
        TelegramCommand::Dialogs => dialogs(archive, format),
        TelegramCommand::Library(args) => library_command(args, format),
        TelegramCommand::Status => status(archive, format),
    }
}

fn paths() -> Result<AppPaths> {
    AppPaths::resolve().map_err(CliError::from)
}

/// `<settings_dir>/telegram/chats.toml`, the library the collector watches.
fn library_path(paths: &AppPaths) -> PathBuf {
    paths.settings_dir().join("telegram").join("chats.toml")
}

fn session_path(paths: &AppPaths) -> PathBuf {
    paths.data_dir().join("telegram").join("session.sqlite")
}

/// The archive the settings point at, with `--archive` winning over them.
fn resolve_archive(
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
            "the demo archive cannot receive collected messages; choose a folder with --archive",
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

/// The outcome of asking for the facade: running, or refused because the window holds the
/// archive.
enum Started {
    Ready(TelegramService),
    Busy,
}

fn start_service(paths: &AppPaths, archive: &ActiveArchive) -> Result<Started> {
    let mut settings = telegram_settings::load(paths);
    if settings.telegram.api_id <= 0 {
        return Err(CliError::message(
            "api_id is not set; set it in the Telegram settings of the application",
        ));
    }
    let api_hash = match credential::load_api_hash() {
        Ok(Some(hash)) => hash,
        Ok(None) => {
            return Err(CliError::message(
                "api_hash is not stored; add it in the Telegram settings of the application",
            ));
        }
        Err(error) => return Err(CliError::from_display(error)),
    };
    // Only for this process: what the settings file says stays as the person left it.
    settings.collector.enabled = true;
    let (events, _receiver) = unbounded();
    match TelegramService::start(
        ServiceConfig::for_paths(paths, settings, archive.root.clone(), Some(api_hash)),
        events,
    ) {
        Ok(service) => Ok(Started::Ready(service)),
        Err(TelegramError::ArchiveBusy) => Ok(Started::Busy),
        Err(error) => Err(CliError::from_display(error)),
    }
}

/// The window already collects: the archive lock is held by the same product, and a second
/// authorization under one key is what the lock exists to prevent.
fn busy(format: Format) -> Outcome {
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

fn wait_state(service: &TelegramService, limit: Duration) -> Result<RunState> {
    let started = Instant::now();
    loop {
        let state = service.status().state;
        if state != RunState::Starting {
            return Ok(state);
        }
        if started.elapsed() >= limit {
            return Err(CliError::message(
                "the collector did not start in time; check the connection and try again",
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn not_signed_in() -> CliError {
    CliError::message("not signed in; run `homedeck telegram login` first")
}

fn unreachable() -> CliError {
    CliError::message("Telegram cannot be reached; check the connection and try again")
}

fn stdin_line(label: &str, secret: bool) -> Result<String> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        if secret {
            output::note(
                "This terminal echoes what you type, and your shell may keep it in \
                 scrollback. Pipe it in instead, or use the application's sign-in form.",
            );
        }
        output::note(label);
    }
    let mut line = String::new();
    stdin
        .lock()
        .read_line(&mut line)
        .map_err(|error| CliError::message(format!("cannot read from stdin: {error}")))?;
    let value = line.trim().to_string();
    if value.is_empty() {
        return Err(CliError::message("nothing was given"));
    }
    Ok(value)
}

fn login_reply(service: &TelegramService, command: ServiceCommand) -> Result<LoginReply> {
    match service.command(command).map_err(CliError::from_display)? {
        CommandReply::Login(reply) => Ok(reply),
        _ => Err(CliError::message(
            "the collector answered with something else",
        )),
    }
}

fn login_problem(problem: &str, wait: Option<u32>) -> CliError {
    let text = match problem {
        "wrong_code" => "the code is wrong".to_string(),
        "code_expired" => "the code has expired; sign in again".to_string(),
        "wrong_password" => "the password is wrong".to_string(),
        "bad_phone" => "the phone number was refused".to_string(),
        "flood_wait" => match wait {
            Some(seconds) => format!("Telegram asks to wait {seconds} s before trying again"),
            None => "Telegram asks to wait before trying again".to_string(),
        },
        "peer_flood" => "Telegram limits this account; try again later".to_string(),
        "network" | "timeout" => "Telegram cannot be reached; check the connection".to_string(),
        other => format!("sign-in failed ({other})"),
    };
    CliError::message(text)
}

#[derive(Serialize)]
struct AccountReport {
    signed_in: bool,
}

fn login(named: Option<&Path>, format: Format) -> Result<Outcome> {
    let paths = paths()?;
    let archive = resolve_archive(&paths, named, true)?;
    let Started::Ready(service) = start_service(&paths, &archive)? else {
        return Ok(busy(format));
    };
    let outcome = (|| -> Result<bool> {
        match wait_state(&service, READY_LIMIT)? {
            RunState::Running => return Ok(false),
            RunState::NeedLogin => {}
            RunState::Error => return Err(unreachable()),
            other => {
                return Err(CliError::message(format!(
                    "the collector is in an unexpected state ({other:?})"
                )));
            }
        }
        let phone = stdin_line("Phone number, with the country code: ", false)?;
        let mut reply = login_reply(&service, ServiceCommand::LoginStart { phone })?;
        loop {
            if let Some(problem) = reply.problem {
                return Err(login_problem(problem, reply.wait_seconds));
            }
            match reply.step {
                LoginStep::Authorized => return Ok(true),
                LoginStep::NeedCode => {
                    let code = stdin_line("The code Telegram sent: ", true)?;
                    reply = login_reply(&service, ServiceCommand::LoginCode { code })?;
                }
                LoginStep::NeedPassword => {
                    let password = stdin_line("Two-step verification password: ", true)?;
                    reply = login_reply(
                        &service,
                        ServiceCommand::LoginPassword {
                            password: SecretString::new(password),
                        },
                    )?;
                }
                LoginStep::NeedPhone => {
                    return Err(CliError::message("the sign-in did not start; try again"));
                }
            }
        }
    })();
    service.stop(STOP_LIMIT);
    let signed_in = outcome?;
    if format.is_json() {
        output::emit_json("telegram_login", AccountReport { signed_in: true })?;
        return Ok(Outcome::Success);
    }
    if signed_in {
        output::line("Signed in.");
    } else {
        output::line("Already signed in.");
    }
    Ok(Outcome::Success)
}

fn logout(named: Option<&Path>, format: Format) -> Result<Outcome> {
    let paths = paths()?;
    let archive = resolve_archive(&paths, named, true)?;
    let Started::Ready(service) = start_service(&paths, &archive)? else {
        return Ok(busy(format));
    };
    let outcome = (|| -> Result<bool> {
        match wait_state(&service, READY_LIMIT)? {
            RunState::Running => {}
            RunState::NeedLogin => return Ok(false),
            RunState::Error => return Err(unreachable()),
            other => {
                return Err(CliError::message(format!(
                    "the collector is in an unexpected state ({other:?})"
                )));
            }
        }
        service
            .command(ServiceCommand::Logout)
            .map_err(CliError::from_display)?;
        Ok(true)
    })();
    service.stop(STOP_LIMIT);
    let logged_out = outcome?;
    if format.is_json() {
        output::emit_json(
            "telegram_logout",
            AccountReport {
                signed_in: !logged_out,
            },
        )?;
        return Ok(Outcome::Success);
    }
    if logged_out {
        output::line("Signed out; the session was ended on Telegram's side.");
    } else {
        output::line("Not signed in.");
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
struct DialogLine {
    chat_id: i64,
    kind: &'static str,
    title: String,
    username: Option<String>,
    link: Option<String>,
}

fn dialog_payload(dialogs: &[homedeck_telegram::DialogInfo]) -> Vec<DialogLine> {
    dialogs
        .iter()
        .map(|dialog| DialogLine {
            chat_id: dialog.chat_id,
            kind: dialog.kind.as_str(),
            title: dialog.title.clone(),
            username: dialog.username.clone(),
            link: dialog
                .username
                .as_ref()
                .map(|name| format!("https://t.me/{name}")),
        })
        .collect()
}

fn dialogs(named: Option<&Path>, format: Format) -> Result<Outcome> {
    let paths = paths()?;
    let archive = resolve_archive(&paths, named, true)?;
    let Started::Ready(service) = start_service(&paths, &archive)? else {
        return Ok(busy(format));
    };
    let outcome = (|| -> Result<Vec<homedeck_telegram::DialogInfo>> {
        match wait_state(&service, READY_LIMIT)? {
            RunState::Running => {}
            RunState::NeedLogin => return Err(not_signed_in()),
            RunState::Error => return Err(unreachable()),
            other => {
                return Err(CliError::message(format!(
                    "the collector is in an unexpected state ({other:?})"
                )));
            }
        }
        match service
            .command(ServiceCommand::ListDialogs)
            .map_err(CliError::from_display)?
        {
            CommandReply::Dialogs(dialogs) => Ok(dialogs),
            _ => Err(CliError::message(
                "the collector answered with something else",
            )),
        }
    })();
    service.stop(STOP_LIMIT);
    let dialogs = outcome?;
    let lines = dialog_payload(&dialogs);
    if format.is_json() {
        output::emit_json("telegram_dialogs", &lines)?;
        return Ok(Outcome::Success);
    }
    output::line(format!("{} group(s) and channel(s):", lines.len()));
    for line in &lines {
        output::line(format!(
            "  {}  {}  {}{}",
            line.chat_id,
            line.kind,
            line.title,
            line.username
                .as_ref()
                .map(|name| format!("  @{name}"))
                .unwrap_or_default()
        ));
    }
    Ok(Outcome::Success)
}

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

fn print_library(lines: &[LibraryLine]) {
    let enabled = lines.iter().filter(|line| line.enabled).count();
    output::line(format!("{} chat(s), {enabled} enabled:", lines.len()));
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

fn library_command(args: &TelegramLibraryArgs, format: Format) -> Result<Outcome> {
    let paths = paths()?;
    let path = library_path(&paths);
    match &args.command {
        TelegramLibraryCommand::List => {}
        TelegramLibraryCommand::Add(TelegramLibraryAddArgs { reference, name }) => {
            let reference = reference.trim();
            if reference.is_empty() {
                return Err(CliError::message("the reference must not be empty"));
            }
            let name = name
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty());
            library::add_entry(&path, reference, name).map_err(CliError::from_display)?;
        }
        TelegramLibraryCommand::Enable(TelegramLibraryChatArgs { chat }) => {
            library::set_enabled(&path, chat, true).map_err(CliError::from_display)?;
        }
        TelegramLibraryCommand::Disable(TelegramLibraryChatArgs { chat }) => {
            library::set_enabled(&path, chat, false).map_err(CliError::from_display)?;
        }
        TelegramLibraryCommand::Remove(TelegramLibraryChatArgs { chat }) => {
            library::remove_entry(&path, chat).map_err(CliError::from_display)?;
        }
    }
    let library = library::load_library(&path).map_err(CliError::from_display)?;
    let lines = library_lines(&library);
    if format.is_json() {
        output::emit_json("telegram_library", &lines)?;
    } else {
        print_library(&lines);
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
struct StatusReport {
    api_id: Option<i64>,
    api_hash_stored: bool,
    session_present: bool,
    collection_enabled: bool,
    archive: String,
    archive_kind: &'static str,
    library: Vec<LibraryLine>,
}

fn status(named: Option<&Path>, format: Format) -> Result<Outcome> {
    let paths = paths()?;
    let settings = telegram_settings::load(&paths);
    let api_id = (settings.telegram.api_id > 0).then_some(settings.telegram.api_id);
    let api_hash_stored = credential::has_api_hash();
    let session_present = std::fs::metadata(session_path(&paths))
        .map(|metadata| metadata.len() > 0)
        .unwrap_or(false);
    let archive = resolve_archive(&paths, named, false)?;
    let library = library::load_library(&library_path(&paths)).map_err(CliError::from_display)?;
    let report = StatusReport {
        api_id,
        api_hash_stored,
        session_present,
        collection_enabled: settings.collector.enabled,
        archive: archive.root.display().to_string(),
        archive_kind: archive.kind.as_str(),
        library: library_lines(&library),
    };
    if format.is_json() {
        output::emit_json("telegram_status", &report)?;
        return Ok(Outcome::Success);
    }
    output::line(format!(
        "Account: {}",
        if report.session_present {
            "a session is stored"
        } else {
            "not signed in"
        }
    ));
    output::line(format!(
        "api_id: {}",
        report
            .api_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| "not set".to_string())
    ));
    output::line(format!(
        "api_hash: {}",
        if report.api_hash_stored {
            "stored"
        } else {
            "not stored"
        }
    ));
    output::line(format!(
        "Collection: {}",
        if report.collection_enabled {
            "on"
        } else {
            "off"
        }
    ));
    output::line(format!(
        "Archive: {} ({})",
        report.archive, report.archive_kind
    ));
    let enabled = report.library.iter().filter(|line| line.enabled).count();
    output::line(format!(
        "Library: {} chat(s), {enabled} enabled",
        report.library.len()
    ));
    for line in &report.library {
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
    Ok(Outcome::Success)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library_with(text: &str) -> (tempfile::TempDir, PathBuf) {
        let home = tempfile::tempdir().expect("home");
        let path = home.path().join("settings/telegram/chats.toml");
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, text).expect("write");
        (home, path)
    }

    #[test]
    fn library_lines_never_show_a_full_invite_hash() {
        let (_home, path) = library_with(
            "[[chat]]\nref = \"t.me/+AbCdEfGh123456\"\nname = \"Hidden\"\n[[chat]]\nref = \"@open\"\nenabled = false\n",
        );
        let lines = library_lines(&library::load_library(&path).expect("valid"));
        for line in &lines {
            assert!(!line.reference.contains("AbCdEfGh123456"), "{line:?}");
        }
        assert_eq!(lines.len(), 2);
        assert!(lines[0].enabled);
        assert!(!lines[1].enabled);
    }

    #[test]
    fn every_login_problem_becomes_a_sentence_and_only_flood_wait_names_a_delay() {
        assert!(
            login_problem("wrong_code", None)
                .to_string()
                .contains("code")
        );
        assert!(
            login_problem("flood_wait", Some(42))
                .to_string()
                .contains("42")
        );
        assert!(
            !login_problem("wrong_password", None)
                .to_string()
                .contains("42")
        );
    }

    #[test]
    fn a_report_of_the_collector_carries_no_secret() {
        let report = StatusReport {
            api_id: Some(12345),
            api_hash_stored: true,
            session_present: true,
            collection_enabled: true,
            archive: "/home/person/atlas".to_string(),
            archive_kind: "setting",
            library: Vec::new(),
        };
        let json = serde_json::to_value(&report).expect("json");
        let object = json.as_object().expect("object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "api_hash_stored",
                "api_id",
                "archive",
                "archive_kind",
                "collection_enabled",
                "library",
                "session_present",
            ]
        );
        assert!(object["api_hash_stored"].is_boolean());
    }

    #[test]
    fn the_archive_flag_wins_and_a_missing_folder_is_refused() {
        let home = tempfile::tempdir().expect("home");
        let paths = AppPaths::for_root(home.path());
        let chosen = home.path().join("chosen");
        std::fs::create_dir_all(&chosen).expect("mkdir");
        let expected = homedeck_core::canonicalize_existing(&chosen).expect("canonical");
        let active = resolve_archive(&paths, Some(&chosen), false).expect("named");
        assert_eq!(active.root, expected);
        let missing = home.path().join("not-there");
        let error = resolve_archive(&paths, Some(&missing), true).expect_err("missing");
        assert!(error.to_string().contains("not-there") || error.to_string().contains("--archive"));
    }

    #[test]
    fn the_demo_archive_is_refused_for_collection() {
        let home = tempfile::tempdir().expect("home");
        let paths = AppPaths::for_root(home.path());
        archive_settings::save(
            paths.settings_dir(),
            &archive_settings::ArchiveSettings {
                archive_root: None,
                use_demo: true,
            },
        )
        .expect("save");
        let error = resolve_archive(&paths, None, true).expect_err("demo");
        assert!(error.to_string().contains("demo"), "{error}");
    }
}
