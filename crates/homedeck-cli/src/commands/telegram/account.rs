//! The account and the library: `login`, `logout`, `dialogs`, `library`, `status`.

use std::io::{BufRead, IsTerminal};
use std::path::Path;

use crossbeam_channel::unbounded;
use homedeck_chats::library;
use homedeck_telegram::{
    CommandReply, DialogInfo, LoginReply, LoginStep, RunState, SecretString, ServiceCommand,
    credential, paths as telegram_paths, settings as telegram_settings,
};
use serde::Serialize;

use super::{
    LibraryLine, Session, busy, library_lines, load_library, open_session, paths, print_library,
    resolve_archive,
};
use crate::cli::{
    TelegramLibraryAddArgs, TelegramLibraryArgs, TelegramLibraryChatArgs, TelegramLibraryCommand,
};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

/// Opens a collector for an account command; `Err(Outcome)` is the answer when the window
/// holds the archive.
fn account_session(
    named: Option<&Path>,
    format: Format,
) -> Result<std::result::Result<Session, Outcome>> {
    let paths = paths()?;
    let archive = resolve_archive(&paths, named, true)?;
    let (events, _ignored) = unbounded();
    Ok(open_session(&paths, &archive, events)?.ok_or_else(|| busy(format)))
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

fn other_reply() -> CliError {
    CliError::message("the collector answered with something else")
}

fn login_reply(session: &Session, command: ServiceCommand) -> Result<LoginReply> {
    match session
        .service
        .command(command)
        .map_err(CliError::from_display)?
    {
        CommandReply::Login(reply) => Ok(reply),
        _ => Err(other_reply()),
    }
}

pub(super) fn login_problem(problem: &str, wait: Option<u32>) -> CliError {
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

/// Walks the sign-in through stdin; `false` when the account was signed in already.
fn sign_in(session: &Session) -> Result<bool> {
    if session.state != RunState::NeedLogin {
        return Ok(false);
    }
    let phone = stdin_line("Phone number, with the country code: ", false)?;
    let mut reply = login_reply(session, ServiceCommand::LoginStart { phone })?;
    loop {
        if let Some(problem) = reply.problem {
            return Err(login_problem(problem, reply.wait_seconds));
        }
        reply = match reply.step {
            LoginStep::Authorized => return Ok(true),
            LoginStep::NeedCode => {
                let code = stdin_line("The code Telegram sent: ", true)?;
                login_reply(session, ServiceCommand::LoginCode { code })?
            }
            LoginStep::NeedPassword => {
                let password =
                    SecretString::new(stdin_line("Two-step verification password: ", true)?);
                login_reply(session, ServiceCommand::LoginPassword { password })?
            }
            LoginStep::NeedPhone => {
                return Err(CliError::message("the sign-in did not start; try again"));
            }
        };
    }
}

pub(super) fn login(named: Option<&Path>, format: Format) -> Result<Outcome> {
    let session = match account_session(named, format)? {
        Ok(session) => session,
        Err(outcome) => return Ok(outcome),
    };
    let signed_in_now = sign_in(&session)?;
    drop(session);
    if format.is_json() {
        output::emit_json("telegram_login", AccountReport { signed_in: true })?;
    } else if signed_in_now {
        output::line("Signed in.");
    } else {
        output::line("Already signed in.");
    }
    Ok(Outcome::Success)
}

pub(super) fn logout(named: Option<&Path>, format: Format) -> Result<Outcome> {
    let session = match account_session(named, format)? {
        Ok(session) => session,
        Err(outcome) => return Ok(outcome),
    };
    let logged_out = session.state != RunState::NeedLogin;
    if logged_out {
        session
            .service
            .command(ServiceCommand::Logout)
            .map_err(CliError::from_display)?;
    }
    drop(session);
    if format.is_json() {
        output::emit_json("telegram_logout", AccountReport { signed_in: false })?;
    } else if logged_out {
        output::line("Signed out; the session was ended on Telegram's side.");
    } else {
        output::line("Not signed in.");
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
pub(super) struct DialogLine {
    chat_id: i64,
    kind: &'static str,
    title: String,
    username: Option<String>,
    link: Option<String>,
}

pub(super) fn dialog_payload(dialogs: &[DialogInfo]) -> Vec<DialogLine> {
    dialogs
        .iter()
        .map(|dialog| DialogLine {
            chat_id: dialog.chat_id,
            kind: dialog.kind.as_str(),
            title: dialog.title.clone(),
            username: dialog.username.clone(),
            link: dialog
                .username
                .as_deref()
                .map(homedeck_chats::refs::public_link),
        })
        .collect()
}

pub(super) fn dialogs(named: Option<&Path>, format: Format) -> Result<Outcome> {
    let session = match account_session(named, format)? {
        Ok(session) => session,
        Err(outcome) => return Ok(outcome),
    };
    session.require_signed_in()?;
    let dialogs = match session
        .service
        .command(ServiceCommand::ListDialogs)
        .map_err(CliError::from_display)?
    {
        CommandReply::Dialogs(dialogs) => dialogs,
        _ => return Err(other_reply()),
    };
    drop(session);
    let lines = dialog_payload(&dialogs);
    if format.is_json() {
        output::emit_json("telegram_dialogs", serde_json::json!({ "dialogs": lines }))?;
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

pub(super) fn library_command(args: &TelegramLibraryArgs, format: Format) -> Result<Outcome> {
    let paths = paths()?;
    let path = telegram_paths::library_path(&paths);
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
    let lines = library_lines(&load_library(&paths)?);
    if format.is_json() {
        output::emit_json("telegram_library", serde_json::json!({ "library": lines }))?;
    } else {
        print_library("", &lines);
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
pub(super) struct StatusReport {
    pub(super) api_id: Option<i64>,
    pub(super) api_hash_stored: bool,
    pub(super) session_present: bool,
    pub(super) collection_enabled: bool,
    pub(super) archive: String,
    pub(super) archive_kind: &'static str,
    pub(super) library: Vec<LibraryLine>,
}

fn word(flag: bool, yes: &'static str, no: &'static str) -> &'static str {
    if flag { yes } else { no }
}

pub(super) fn status(named: Option<&Path>, format: Format) -> Result<Outcome> {
    let paths = paths()?;
    let settings = telegram_settings::load(&paths);
    let archive = resolve_archive(&paths, named, false)?;
    let report = StatusReport {
        api_id: (settings.telegram.api_id > 0).then_some(settings.telegram.api_id),
        api_hash_stored: credential::has_api_hash(),
        session_present: telegram_paths::session_present(&paths),
        collection_enabled: settings.collector.enabled,
        archive: archive.root.display().to_string(),
        archive_kind: archive.kind.as_str(),
        library: library_lines(&load_library(&paths)?),
    };
    if format.is_json() {
        output::emit_json("telegram_status", &report)?;
        return Ok(Outcome::Success);
    }
    output::line(format!(
        "Account: {}",
        word(
            report.session_present,
            "a session is stored",
            "not signed in"
        )
    ));
    output::line(format!(
        "api_id: {}",
        report
            .api_id
            .map_or_else(|| "not set".to_string(), |id| id.to_string())
    ));
    output::line(format!(
        "api_hash: {}",
        word(report.api_hash_stored, "stored", "not stored")
    ));
    output::line(format!(
        "Collection: {}",
        word(report.collection_enabled, "on", "off")
    ));
    output::line(format!(
        "Archive: {} ({})",
        report.archive, report.archive_kind
    ));
    print_library("Library: ", &report.library);
    Ok(Outcome::Success)
}
