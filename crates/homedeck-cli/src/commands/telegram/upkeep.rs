//! The archive's upkeep without connecting: `trim`, `backfill --deeper`, `check`,
//! `export-json`. Each one that writes holds the archive lock for its duration, so it refuses
//! while the window collects instead of racing its writer.

use std::path::Path;

use homedeck_chats::integrity::{self, CheckIssue, Severity};
use homedeck_chats::layout::find_chat_folder;
use homedeck_chats::state::lower_floor;
use homedeck_chats::trim::{Trimmer, preview_percent};
use homedeck_chats::{export, lock::ArchiveLock};
use homedeck_telegram::{Clock, SystemClock};
use homedeck_tokens::format_bytes;
use serde::Serialize;

use super::{busy, load_library, lock_archive, paths, resolve_archive, select_archive_chat};
use crate::cli::{TelegramBackfillArgs, TelegramCheckArgs, TelegramExportArgs, TelegramTrimArgs};
use crate::error::{CliError, Result};
use crate::exit::Outcome;
use crate::output::{self, Format};

/// The archive locked for this command, and the chat a `--chat` names in it.
struct Locked {
    lock: ArchiveLock,
    chat: Option<i64>,
}

/// `Err(Outcome)` is the answer when the window holds the archive.
fn lock_for(
    named: Option<&Path>,
    chat: Option<&str>,
    format: Format,
) -> Result<std::result::Result<Locked, Outcome>> {
    let paths = paths()?;
    let archive = resolve_archive(&paths, named, true)?;
    let Some(lock) = lock_archive(&archive.root)? else {
        return Ok(Err(busy(format)));
    };
    let chat = match chat {
        None => None,
        Some(selector) => Some(select_archive_chat(
            &archive.root,
            &load_library(&paths)?,
            selector,
        )?),
    };
    Ok(Ok(Locked { lock, chat }))
}

#[derive(Serialize)]
struct TrimLine {
    chat_id: i64,
    title: String,
    records_deleted: u64,
    parts_deleted: usize,
}

#[derive(Serialize)]
struct TrimReport {
    applied: bool,
    percent: u8,
    records_deleted: u64,
    parts_deleted: usize,
    bytes_freed: u64,
    chats: Vec<TrimLine>,
}

pub(super) fn trim(
    named: Option<&Path>,
    args: &TelegramTrimArgs,
    format: Format,
) -> Result<Outcome> {
    let percent: u8 = args
        .percent
        .parse()
        .map_err(|_| CliError::message("the share must be 25, 50 or 75"))?;
    let locked = match lock_for(named, args.chat.as_deref(), format)? {
        Ok(locked) => locked,
        Err(outcome) => return Ok(outcome),
    };
    let preview = preview_percent(locked.lock.root(), percent, locked.chat)
        .map_err(CliError::from_display)?;
    let mut report = TrimReport {
        applied: false,
        percent,
        records_deleted: preview.records_deleted(),
        parts_deleted: preview.parts_deleted(),
        bytes_freed: preview.bytes_freed(),
        chats: preview
            .chats
            .iter()
            .map(|chat| TrimLine {
                chat_id: chat.chat_id,
                title: chat.title.clone(),
                records_deleted: chat.records_deleted,
                parts_deleted: chat.parts_deleted,
            })
            .collect(),
    };
    if args.yes {
        let done = Trimmer::new(&locked.lock, SystemClock)
            .trim_percent(percent, locked.chat)
            .map_err(CliError::from_display)?;
        report.applied = true;
        report.records_deleted = done.trimmed_records;
        report.parts_deleted = done.deleted_parts.len();
        report.bytes_freed = done.freed_bytes;
        for path in &done.media_left {
            output::note(format!("warning: could not delete {}", path.display()));
        }
    }
    drop(locked);
    if format.is_json() {
        output::emit_json("telegram_trim", &report)?;
        return Ok(Outcome::Success);
    }
    for chat in &report.chats {
        output::line(format!(
            "  {}  {}  {} record(s), {} part(s)",
            chat.chat_id, chat.title, chat.records_deleted, chat.parts_deleted
        ));
    }
    let summary = format!(
        "{} record(s) in {} part(s), {}",
        report.records_deleted,
        report.parts_deleted,
        format_bytes(report.bytes_freed)
    );
    if report.applied {
        output::line(format!("Deleted {summary}."));
    } else {
        output::line(format!(
            "Would delete the oldest {percent}%: {summary}. Add --yes to delete; this cannot be undone."
        ));
    }
    Ok(Outcome::Success)
}

#[derive(Serialize)]
struct BackfillReport {
    chats: Vec<i64>,
    unreadable: Vec<String>,
}

pub(super) fn backfill(
    named: Option<&Path>,
    args: &TelegramBackfillArgs,
    format: Format,
) -> Result<Outcome> {
    let locked = match lock_for(named, args.chat.as_deref(), format)? {
        Ok(locked) => locked,
        Err(outcome) => return Ok(outcome),
    };
    let lowered = lower_floor(&locked.lock, locked.chat, SystemClock.now())
        .map_err(CliError::from_display)?;
    drop(locked);
    let report = BackfillReport {
        chats: lowered.chats,
        unreadable: lowered
            .unreadable
            .iter()
            .map(|folder| folder.display().to_string())
            .collect(),
    };
    if format.is_json() {
        output::emit_json("telegram_backfill", &report)?;
        return Ok(Outcome::Success);
    }
    for folder in &report.unreadable {
        output::note(format!(
            "warning: {folder} cannot be read right now; skipped"
        ));
    }
    output::line(format!(
        "Lowered the floor of {} chat(s); the next run fetches the older history.",
        report.chats.len()
    ));
    Ok(Outcome::Success)
}

#[derive(Serialize)]
struct IssueLine {
    chat_id: Option<i64>,
    folder: String,
    severity: &'static str,
    message: String,
}

fn issue_lines(issues: &[CheckIssue]) -> Vec<IssueLine> {
    issues
        .iter()
        .map(|issue| IssueLine {
            chat_id: issue.chat_id,
            folder: issue.folder.clone(),
            severity: issue.severity.as_str(),
            message: issue.message.clone(),
        })
        .collect()
}

pub(super) fn check(
    named: Option<&Path>,
    args: &TelegramCheckArgs,
    format: Format,
) -> Result<Outcome> {
    let issues = if args.repair {
        let locked = match lock_for(named, None, format)? {
            Ok(locked) => locked,
            Err(outcome) => return Ok(outcome),
        };
        integrity::repair(&locked.lock, SystemClock.now()).map_err(CliError::from_display)?
    } else {
        let paths = paths()?;
        let archive = resolve_archive(&paths, named, false)?;
        if !archive.root.is_dir() {
            return Err(CliError::message(format!(
                "there is no archive at {}",
                archive.root.display()
            )));
        }
        integrity::check(&archive.root).map_err(CliError::from_display)?
    };
    let failed = issues.iter().any(|issue| issue.severity == Severity::Error);
    let lines = issue_lines(&issues);
    if format.is_json() {
        output::emit_json(
            "telegram_check",
            serde_json::json!({ "issues": lines, "errors": failed }),
        )?;
    } else if lines.is_empty() {
        output::line("No problems found.");
    } else {
        for line in &lines {
            let place = line
                .chat_id
                .map_or_else(|| line.folder.clone(), |id| format!("{id} {}", line.folder));
            output::line(format!("[{}] {place}: {}", line.severity, line.message));
        }
    }
    Ok(if failed {
        Outcome::Incomplete
    } else {
        Outcome::Success
    })
}

#[derive(Serialize)]
struct ExportReport {
    path: String,
    records: u64,
    skipped: u64,
}

pub(super) fn export_json(
    named: Option<&Path>,
    args: &TelegramExportArgs,
    format: Format,
) -> Result<Outcome> {
    let locked = match lock_for(named, Some(&args.chat), format)? {
        Ok(locked) => locked,
        Err(outcome) => return Ok(outcome),
    };
    let chat_id = locked
        .chat
        .ok_or_else(|| CliError::message("no chat was named"))?;
    let folder = find_chat_folder(locked.lock.root(), chat_id)
        .map_err(CliError::from_display)?
        .ok_or_else(|| CliError::message(format!("no stored data for chat {chat_id}")))?;
    let written = export::export_json(&folder, args.out.as_deref(), args.names)
        .map_err(CliError::from_display)?;
    drop(locked);
    let report = ExportReport {
        path: written.path.display().to_string(),
        records: written.records,
        skipped: written.skipped,
    };
    if format.is_json() {
        output::emit_json("telegram_export_json", &report)?;
    } else {
        output::line(format!(
            "Wrote {} record(s) to {}.",
            report.records, report.path
        ));
        if !args.names {
            output::note("Sender names were left out; --names keeps them (personal data).");
        }
    }
    Ok(Outcome::Success)
}
