//! The invented chat: the one of `deploy/smoke/invented_archive.py`, written in the archive's
//! own format through `homedeck-chats` so the indexer reads it like any collected chat. Its
//! identity is `server_common::selfcheck`, which no real chat can have. The dates are in 2001:
//! far outside every window a report, a digest or the hot topics look at, so none of them
//! counts it while it exists.

use std::path::Path;

use homedeck_chats::layout::chat_folder_name;
use homedeck_chats::store::ChatStore;
use homedeck_chats::time::UtcSeconds;
use homedeck_chats::writer::FixedClock;
use homedeck_chats::{BackfillState, MessageRecord, Phase, Record};
use server_common::selfcheck::{CHAT_ID, SLUG, TITLE};

use crate::error::CliError;

const MAX_CHUNK_BYTES: u64 = 20 * 1024 * 1024;
const FIRST_SENDER_ID: i64 = 700;

pub(crate) struct Line {
    pub(crate) id: i64,
    pub(crate) at: &'static str,
    pub(crate) text: &'static str,
    pub(crate) reply_to: Option<i64>,
}

pub(crate) const LINES: [Line; 8] = [
    Line {
        id: 1,
        at: "2001-02-10T12:00:00Z",
        text: "Открыл новый счёт в банке, комиссия за перевод два процента",
        reply_to: None,
    },
    Line {
        id: 2,
        at: "2001-02-10T12:05:00Z",
        text: "А какие документы просили? Паспорт и адрес?",
        reply_to: Some(1),
    },
    Line {
        id: 3,
        at: "2001-02-10T12:07:00Z",
        text: "Да, паспорт и подтверждение адреса, карта пришла через неделю",
        reply_to: Some(2),
    },
    Line {
        id: 4,
        at: "2001-02-12T09:00:00Z",
        text: "La cédula de identidad vence en marzo, hay que renovar el trámite",
        reply_to: None,
    },
    Line {
        id: 5,
        at: "2001-03-15T15:00:00Z",
        text: "Ищу квартиру в аренду, два месяца залога, центр города",
        reply_to: None,
    },
    Line {
        id: 6,
        at: "2001-03-15T15:10:00Z",
        text: "The bank account was opened in three days, no monthly fee",
        reply_to: None,
    },
    Line {
        id: 7,
        at: "2001-03-16T18:30:00Z",
        text: "Статья про налоги для резидентов: https://example.org/taxes",
        reply_to: None,
    },
    Line {
        id: 8,
        at: "2001-03-17T10:00:00Z",
        text: "Перевод из банка дошёл за час, комиссию вернули",
        reply_to: None,
    },
];

pub(crate) struct Probe {
    pub(crate) language: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected: &'static [i64],
}

pub(crate) const PROBES: [Probe; 3] = [
    Probe {
        language: "Russian",
        query: "комиссия",
        expected: &[1, 8],
    },
    Probe {
        language: "Spanish",
        query: "cédula",
        expected: &[4],
    },
    Probe {
        language: "English",
        query: "monthly fee",
        expected: &[6],
    },
];

pub(crate) const QUESTION: &str =
    "How long did it take to open the bank account, and was there a monthly fee?";

pub(crate) fn is_invented_message(msg_id: i64) -> bool {
    LINES.iter().any(|line| line.id == msg_id)
}

fn records() -> Result<Vec<Record>, CliError> {
    LINES
        .iter()
        .map(|line| {
            let date = UtcSeconds::parse(line.at)
                .ok_or_else(|| CliError::other("a date of the invented chat does not parse"))?;
            Ok(Record::Message(MessageRecord {
                chat_id: CHAT_ID,
                msg_id: line.id,
                date,
                fetched_at: date,
                text: line.text.to_string(),
                edit_date: None,
                sender_id: Some(FIRST_SENDER_ID + line.id % 3),
                sender_name: None,
                sender_username: None,
                reply_to_msg_id: line.reply_to,
                topic_id: None,
                grouped_id: None,
                forwarded: false,
                service: None,
                link: None,
                media: None,
            }))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Written {
    pub(crate) messages: u64,
    pub(crate) parts: usize,
}

/// Writes the chat under `root`, which must already be an archive folder. The archive lock is
/// not taken: the folder is this chat's own, which the collector never opens.
pub(crate) fn write(root: &Path, now: UtcSeconds) -> Result<Written, CliError> {
    if !root.is_dir() {
        return Err(CliError::other("the archive folder does not exist"));
    }
    let mut store = ChatStore::new(
        root,
        CHAT_ID,
        chat_folder_name(SLUG, CHAT_ID),
        MAX_CHUNK_BYTES,
        FixedClock(now),
    );
    let mut state = store.open_or_create(TITLE, None).map_err(CliError::other)?;
    state = store.append(&state, &records()?).map_err(CliError::other)?;
    state.phase = Phase::Live.as_str().to_string();
    state.backfill = BackfillState {
        done: true,
        head_id: state.last_id,
        oldest_done_id: 1,
        started_at: None,
    };
    let saved = store.save(&state).map_err(CliError::other)?;
    Ok(Written {
        messages: saved.total_records(),
        parts: saved.chunks.len(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Removal {
    Absent,
    Removed,
}

/// Removes this chat's folder and nothing else: the name is the reserved one, it must be a real
/// folder (never a link, which is not followed), and it may hold regular files only, which is
/// all the writer ever puts in it.
pub(crate) fn remove(root: &Path) -> Result<Removal, CliError> {
    let folder = root.join(chat_folder_name(SLUG, CHAT_ID));
    let metadata = match std::fs::symlink_metadata(&folder) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Removal::Absent),
        Err(error) => {
            return Err(CliError::other(format!(
                "cannot look at the folder: {}",
                error.kind()
            )));
        }
    };
    if !metadata.file_type().is_dir() {
        return Err(CliError::other(
            "the self-check folder is a link or a file, not a folder; it was left alone",
        ));
    }
    let entries = std::fs::read_dir(&folder)
        .map_err(|error| CliError::other(format!("cannot list the folder: {}", error.kind())))?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            CliError::other(format!("cannot list the folder: {}", error.kind()))
        })?;
        let kind = entry.file_type().map_err(|error| {
            CliError::other(format!("cannot look at an entry: {}", error.kind()))
        })?;
        if !kind.is_file() {
            return Err(CliError::other(
                "the self-check folder holds something other than files; it was left alone",
            ));
        }
    }
    std::fs::remove_dir_all(&folder)
        .map_err(|error| CliError::other(format!("cannot remove the folder: {}", error.kind())))?;
    Ok(Removal::Removed)
}

#[cfg(test)]
mod tests;
