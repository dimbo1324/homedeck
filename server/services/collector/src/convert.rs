//! homedeck-telegram's types to the wire types of `server_common::ctl`.

use homedeck_telegram::{
    CommandReply, DialogInfo, DialogKind, LoginReply, LoginStep, ServiceStatus, TelegramError,
    TrimSummary,
};
use jiff::Timestamp;
use server_common::ctl::{
    CheckIssueWire, CollectorChat, CollectorReply, CollectorStatus, DialogWire, DiskWire,
    FloodWaitWire, LibraryEntryWire,
};

const MAX_MESSAGE_CHARS: usize = 300;

pub(crate) fn stamp(seconds: i64) -> Option<Timestamp> {
    Timestamp::from_second(seconds).ok()
}

pub(crate) fn status_from(status: &ServiceStatus) -> CollectorStatus {
    CollectorStatus {
        at: Timestamp::now(),
        run_state: status.state.as_str().to_string(),
        chats: status
            .chats
            .iter()
            .map(|chat| CollectorChat {
                chat_id: chat.chat_id,
                title: chat.title.clone(),
                phase: chat.phase.clone(),
                last_id: chat.last_id,
                records: chat.records,
                newest_date: chat.newest_date.and_then(|at| stamp(at.0)),
                oldest_date: chat.oldest_date.and_then(|at| stamp(at.0)),
                paused: chat.paused,
                error: chat.error.clone(),
                last_contact_at: chat.last_contact_at.and_then(|at| stamp(at.0)),
                last_recheck_at: chat.last_recheck_at.and_then(|at| stamp(at.0)),
                backfill_kind: chat.backfill.kind.as_str().to_string(),
                backfill_progress: chat.backfill.progress,
                possible_loss_since: chat.possible_loss_since.and_then(|at| stamp(at.0)),
            })
            .collect(),
        disk: status.disk.as_ref().map(|disk| DiskWire {
            free_bytes: disk.free_bytes,
            low_bytes: disk.low_bytes,
            high_bytes: disk.high_bytes,
        }),
        flood_waits: status
            .flood_waits
            .iter()
            .map(|(chat_id, seconds)| FloodWaitWire {
                chat_id: *chat_id,
                seconds: *seconds,
            })
            .collect(),
        warnings: status.warnings.clone(),
        library: status
            .library
            .iter()
            .map(|entry| LibraryEntryWire {
                reference: entry.reference.clone(),
                status: entry.status.to_string(),
                chat_id: entry.chat_id,
            })
            .collect(),
        library_synced: status.library_synced,
    }
}

pub(crate) fn error_reply(code: &str, message: impl Into<String>) -> CollectorReply {
    let message: String = message.into().chars().take(MAX_MESSAGE_CHARS).collect();
    CollectorReply::Error {
        code: code.to_string(),
        message,
    }
}

/// `TelegramError` texts never hold a message, a name, a number or an invitation hash (the
/// crate's own rule), so the text is safe to send back.
pub(crate) fn telegram_error(error: &TelegramError) -> CollectorReply {
    error_reply(error.code(), error.to_string())
}

/// The step in the words of `LoginState`. A sign-in still waiting for a phone number after a
/// reply is one that failed: the front ends start again with `/login`.
fn login_step(step: LoginStep) -> &'static str {
    match step {
        LoginStep::NeedCode => "code_sent",
        LoginStep::NeedPassword => "password_needed",
        LoginStep::Authorized => "signed_in",
        LoginStep::NeedPhone => "failed",
    }
}

fn login_reply(reply: &LoginReply) -> CollectorReply {
    CollectorReply::Login {
        step: login_step(reply.step).to_string(),
        problem: reply.problem.map(str::to_string),
        wait_seconds: reply.wait_seconds,
    }
}

fn dialog_kind(kind: DialogKind) -> &'static str {
    match kind {
        DialogKind::BasicGroup => "group",
        DialogKind::Supergroup => "supergroup",
        DialogKind::Channel => "channel",
        DialogKind::Private => "user",
        DialogKind::Bot => "bot",
        _ => "other",
    }
}

/// Dialogs the account has left, deactivated groups and groups migrated to a supergroup
/// cannot be collected, so they are not offered.
fn dialog_wire(dialog: &DialogInfo) -> Option<DialogWire> {
    if dialog.left || dialog.deactivated || dialog.migrated_to.is_some() {
        return None;
    }
    Some(DialogWire {
        chat_id: dialog.chat_id,
        title: dialog.title.clone(),
        username: dialog.username.clone(),
        kind: dialog_kind(dialog.kind).to_string(),
        members: None,
    })
}

fn trimmed(summary: &TrimSummary) -> CollectorReply {
    CollectorReply::Trimmed {
        parts_deleted: summary.parts_deleted,
        records_trimmed: summary.records_trimmed,
        freed_bytes: summary.freed_bytes,
    }
}

pub(crate) fn reply_from(reply: &CommandReply) -> CollectorReply {
    match reply {
        CommandReply::Done => CollectorReply::Done,
        CommandReply::Chats(count) => CollectorReply::Chats { count: *count },
        CommandReply::Trimmed(summary) => trimmed(summary),
        CommandReply::Checked(issues) => CollectorReply::Checked {
            issues: issues
                .iter()
                .map(|issue| CheckIssueWire {
                    chat_id: issue.chat_id,
                    part: None,
                    kind: issue.severity.as_str().to_string(),
                    detail: issue.message.chars().take(MAX_MESSAGE_CHARS).collect(),
                    repaired: issue.is_repaired(),
                })
                .collect(),
        },
        CommandReply::Login(login) => login_reply(login),
        CommandReply::Dialogs(dialogs) => CollectorReply::Dialogs {
            dialogs: dialogs.iter().filter_map(dialog_wire).collect(),
        },
        _ => error_reply(
            "unsupported",
            "the collector returned a reply this build does not know",
        ),
    }
}

#[cfg(test)]
mod tests;
