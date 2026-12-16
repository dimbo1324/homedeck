//! Collecting from a console: `run` and `recheck`. Both connect, so both refuse while the
//! window holds the archive, and both stop gracefully on Ctrl-C: the live buffers are
//! flushed and the archive lock released before the process ends.

use std::path::Path;

use crossbeam_channel::unbounded;
use homedeck_chats::Phase;
use homedeck_telegram::{
    ChatStatus, Clock, CommandReply, ServiceCommand, ServiceStatus, SystemClock,
    interrupt::console_interrupts,
};
use serde::Serialize;

use super::{
    Ending, Session, busy, load_library, open_session, paths, quit_on_second_interrupt,
    resolve_archive, select_collected_chat, watch,
};
use crate::cli::{TelegramRecheckArgs, TelegramRunArgs};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

const RUN: &str = "telegram_run";
const RECHECK: &str = "telegram_recheck";

/// A chat that will not move further in this run: up to date, unreachable, or failing.
fn settled(chat: &ChatStatus) -> bool {
    chat.phase == Phase::Live.as_str()
        || chat.phase == Phase::NoAccess.as_str()
        || chat.error.is_some()
}

/// Every chat the run is about has caught up, once the library has been looked up.
pub(super) fn caught_up(status: &ServiceStatus, only: Option<i64>) -> bool {
    status.library_synced
        && status
            .chats
            .iter()
            .filter(|chat| only.is_none_or(|wanted| wanted == chat.chat_id))
            .all(settled)
}

#[derive(Serialize)]
struct ChatLine {
    chat_id: i64,
    title: String,
    phase: String,
    records: u64,
    error: Option<String>,
}

#[derive(Serialize)]
struct RunReport {
    interrupted: bool,
    chats: Vec<ChatLine>,
    warnings: Vec<String>,
}

fn report(status: &ServiceStatus, ending: Ending) -> RunReport {
    RunReport {
        interrupted: ending == Ending::Interrupted,
        chats: status
            .chats
            .iter()
            .map(|chat| ChatLine {
                chat_id: chat.chat_id,
                title: chat.title.clone(),
                phase: chat.phase.clone(),
                records: chat.records,
                error: chat.error.clone(),
            })
            .collect(),
        warnings: status.warnings.clone(),
    }
}

fn print_report(command: &'static str, report: &RunReport, format: Format) -> Result<()> {
    if format.is_json() {
        return output::emit_json(command, report);
    }
    if report.interrupted {
        output::line("Stopped.");
    }
    for chat in &report.chats {
        output::line(format!(
            "  {}  {}  {}  {} record(s){}",
            chat.chat_id,
            chat.title,
            chat.phase,
            chat.records,
            chat.error
                .as_ref()
                .map(|error| format!("  ({error})"))
                .unwrap_or_default()
        ));
    }
    for warning in &report.warnings {
        output::note(format!("warning: {warning}"));
    }
    Ok(())
}

/// Waits for the first lookup of the library, then pauses every chat but `chat_id`.
fn keep_only(
    session: &Session,
    events: &crossbeam_channel::Receiver<homedeck_telegram::ServiceEvent>,
    interrupts: &crossbeam_channel::Receiver<()>,
    selector: &str,
    root: &Path,
) -> Result<std::result::Result<i64, Ending>> {
    if watch(session, events, interrupts, |status| status.library_synced)? == Ending::Interrupted {
        return Ok(Err(Ending::Interrupted));
    }
    let paths = paths()?;
    let library = load_library(&paths)?;
    let chat_id = select_collected_chat(root, &library, &session.service.status(), selector)?;
    for other in session.service.status().chats {
        if other.chat_id != chat_id {
            session
                .service
                .command(ServiceCommand::Pause {
                    chat: Some(other.chat_id),
                })
                .map_err(CliError::from_display)?;
        }
    }
    Ok(Ok(chat_id))
}

pub(super) fn run(named: Option<&Path>, args: &TelegramRunArgs, format: Format) -> Result<Outcome> {
    let paths = paths()?;
    let archive = resolve_archive(&paths, named, true)?;
    let interrupts = console_interrupts().map_err(CliError::from_display)?;
    let (sender, events) = unbounded();
    let Some(session) = open_session(&paths, &archive, sender)? else {
        return Ok(busy(format));
    };
    session.require_signed_in()?;
    let only = match args.chat.as_deref() {
        None => None,
        Some(selector) => {
            match keep_only(&session, &events, &interrupts, selector, &archive.root)? {
                Ok(chat_id) => Some(chat_id),
                Err(ending) => return finish(session, interrupts, ending, RUN, format),
            }
        }
    };
    if !format.is_json() {
        output::note(if args.once {
            "Collecting until every chat is up to date. Ctrl-C stops."
        } else {
            "Collecting. Ctrl-C stops."
        });
    }
    let ending = watch(&session, &events, &interrupts, |status| {
        args.once && caught_up(status, only)
    })?;
    finish(session, interrupts, ending, RUN, format)
}

/// Stops the collector — the buffers are flushed and the lock released — and reports.
fn finish(
    session: Session,
    interrupts: crossbeam_channel::Receiver<()>,
    ending: Ending,
    command: &'static str,
    format: Format,
) -> Result<Outcome> {
    if ending == Ending::Interrupted && !format.is_json() {
        output::note("stopping… (press Ctrl-C again to quit at once)");
    }
    quit_on_second_interrupt(interrupts);
    let status = session.service.status();
    drop(session);
    print_report(command, &report(&status, ending), format)?;
    Ok(Outcome::Success)
}

/// Every chat asked for was rechecked after `since`.
fn rechecked(status: &ServiceStatus, only: Option<i64>, since: i64) -> bool {
    let mut chats = status
        .chats
        .iter()
        .filter(|chat| only.is_none_or(|wanted| wanted == chat.chat_id))
        .peekable();
    chats.peek().is_some()
        && chats.all(|chat| {
            chat.error.is_some() || chat.last_recheck_at.is_some_and(|at| at.0 >= since)
        })
}

pub(super) fn recheck(
    named: Option<&Path>,
    args: &TelegramRecheckArgs,
    format: Format,
) -> Result<Outcome> {
    let paths = paths()?;
    let archive = resolve_archive(&paths, named, true)?;
    let interrupts = console_interrupts().map_err(CliError::from_display)?;
    let (sender, events) = unbounded();
    let Some(session) = open_session(&paths, &archive, sender)? else {
        return Ok(busy(format));
    };
    session.require_signed_in()?;
    if watch(&session, &events, &interrupts, |status| {
        status.library_synced
    })? == Ending::Interrupted
    {
        return finish(session, interrupts, Ending::Interrupted, RECHECK, format);
    }
    let only = match args.chat.as_deref() {
        None => None,
        Some(selector) => Some(select_collected_chat(
            &archive.root,
            &load_library(&paths)?,
            &session.service.status(),
            selector,
        )?),
    };
    let since = SystemClock.now().0;
    let reply = session
        .service
        .command(ServiceCommand::Recheck {
            chat: only,
            days: args.days,
        })
        .map_err(CliError::from_display)?;
    if reply == CommandReply::Chats(0) {
        drop(session);
        return Err(CliError::message("the library has no chat to recheck"));
    }
    let ending = watch(&session, &events, &interrupts, |status| {
        rechecked(status, only, since)
    })?;
    finish(session, interrupts, ending, RECHECK, format)
}
