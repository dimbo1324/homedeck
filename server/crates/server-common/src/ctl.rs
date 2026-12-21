//! The collector's command protocol over core NATS (spec F-COL-2):
//! request on `ctl.collector.<command>`, one JSON reply.
//!
//! The control API is the only caller. A phone number, a code and a password travel in a
//! request body and nowhere else; none of them is ever logged or echoed in a reply.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

pub mod commands {
    pub const STATUS: &str = "status";
    pub const PAUSE: &str = "pause";
    pub const RESUME: &str = "resume";
    pub const RECHECK: &str = "recheck";
    pub const REFETCH: &str = "refetch";
    pub const BACKFILL_DEEPER: &str = "backfill_deeper";
    pub const TRIM: &str = "trim";
    pub const CHECK: &str = "check";
    pub const RELOAD_LIBRARY: &str = "reload_library";
    pub const LOGIN_START: &str = "login_start";
    pub const LOGIN_CODE: &str = "login_code";
    pub const LOGIN_PASSWORD: &str = "login_password";
    pub const LOGOUT: &str = "logout";
    pub const LIST_DIALOGS: &str = "list_dialogs";
    pub const WIPE_ARCHIVE: &str = "wipe_archive";
    pub const STORAGE_SWITCH: &str = "storage_switch";
}

/// The body of a request; the subject names the command, the body carries its arguments.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CollectorRequest {
    pub chat_id: Option<i64>,
    pub days: Option<u32>,
    /// `storage_switch` only: the number of the part the archive moves to.
    pub number: Option<u32>,
    pub percent: Option<u8>,
    #[serde(default)]
    pub repair: bool,
    /// `login_start` only. Never logged.
    pub phone: Option<String>,
    /// `login_code` only, separators already removed by the caller. Never logged.
    pub code: Option<String>,
    /// `login_password` only; reaches the collector from `hdctl`, never from the bot.
    pub password: Option<String>,
    /// Who asked, for the collector's own log line: `tg:<id>`, `cli`, `system`.
    pub actor: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum CollectorReply {
    Done,
    Chats {
        count: usize,
    },
    Trimmed {
        parts_deleted: usize,
        records_trimmed: u64,
        freed_bytes: u64,
    },
    /// `wipe_archive`: the chat folders removed from every online part, with the files and
    /// bytes they held, and the parts that are not attached and so were left as they are.
    Wiped {
        chats: usize,
        files: u64,
        bytes: u64,
        #[serde(default)]
        offline_parts: Vec<u32>,
    },
    /// `storage_switch`: the archive is written to part `number` from now on; `chats` folders
    /// were opened there with `files` copied files of `bytes` bytes.
    Switched {
        number: u32,
        chats: usize,
        files: u64,
        bytes: u64,
        skipped_folders: usize,
    },
    Checked {
        issues: Vec<CheckIssueWire>,
    },
    /// `step` is one of the words of [`crate::api::LoginState`].
    Login {
        step: String,
        problem: Option<String>,
        /// With the problem `flood_wait`: how long Telegram asks to wait.
        wait_seconds: Option<u32>,
    },
    Dialogs {
        dialogs: Vec<DialogWire>,
    },
    Status {
        status: Box<CollectorStatus>,
    },
    Error {
        code: String,
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckIssueWire {
    pub chat_id: Option<i64>,
    pub part: Option<String>,
    pub kind: String,
    pub detail: String,
    /// The check found this damage and put it right; `detail` says what it was.
    pub repaired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DialogWire {
    pub chat_id: i64,
    pub title: String,
    pub username: Option<String>,
    /// `channel`, `supergroup`, `group`, `user`, `bot`.
    pub kind: String,
    pub members: Option<u64>,
}

/// `evt.collector.status` and the reply to `status`. Mirrors the collector's own status
/// without anything that identifies a person or an invitation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectorStatus {
    pub at: Timestamp,
    /// `not_configured`, `need_login`, `starting`, `running`, `paused`, `stopping`,
    /// `stopped`, `error`.
    pub run_state: String,
    pub chats: Vec<CollectorChat>,
    pub disk: Option<DiskWire>,
    /// `(chat_id, seconds)` of every flood wait in force.
    pub flood_waits: Vec<FloodWaitWire>,
    pub warnings: Vec<String>,
    pub library: Vec<LibraryEntryWire>,
    pub library_synced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectorChat {
    pub chat_id: i64,
    pub title: String,
    /// `head_backfill`, `catch_up`, `live`, `paused`, `no_access`, `recover`.
    pub phase: String,
    pub last_id: i64,
    pub records: u64,
    pub newest_date: Option<Timestamp>,
    pub oldest_date: Option<Timestamp>,
    pub paused: bool,
    pub error: Option<String>,
    pub last_contact_at: Option<Timestamp>,
    pub last_recheck_at: Option<Timestamp>,
    pub backfill_kind: String,
    pub backfill_progress: Option<f64>,
    pub possible_loss_since: Option<Timestamp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskWire {
    pub free_bytes: u64,
    pub low_bytes: u64,
    pub high_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FloodWaitWire {
    pub chat_id: i64,
    pub seconds: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryEntryWire {
    /// The library reference as the collector reports it (never an invitation hash).
    pub reference: String,
    pub status: String,
    pub chat_id: Option<i64>,
}

#[cfg(test)]
mod tests;
