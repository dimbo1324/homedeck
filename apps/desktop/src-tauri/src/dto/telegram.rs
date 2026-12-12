//! Payloads of the Telegram module's archive commands (Q69). Nothing here carries a
//! message's text or a sender's name: those travel only through the search commands, and
//! sender names not at all.

use serde::{Deserialize, Serialize};

/// One chat folder of the archive, from its `state.json` and its first message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramChatSummary {
    pub chat_id: i64,
    pub title: String,
    pub folder: String,
    pub records: u64,
    pub parts: u64,
    pub bytes: u64,
    /// UTC seconds of the oldest message kept, `None` for a chat with no message yet.
    pub oldest: Option<i64>,
    pub newest: Option<i64>,
    pub phase: String,
    /// Why older messages are gone, in the archive's own words (`manual_trim_50`, `disk`,
    /// `manual_delete`, ...); `None` when nothing was cut.
    pub floor_reason: Option<String>,
}

/// Which archive the module reads and what is in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramArchiveStatus {
    pub root: String,
    /// `demo`, `setting`, `existing_archive` or `default`.
    pub source: String,
    pub is_demo: bool,
    /// Whether the folder exists at all; a missing one is not created by looking at it.
    pub exists: bool,
    /// True under OneDrive, whose sync locks and duplicates data files.
    pub cloud_synced: bool,
    pub chats: Vec<TelegramChatSummary>,
    pub records: u64,
    pub bytes: u64,
    /// Chat folders whose `state.json` could not be read; they are left out of `chats`.
    pub unreadable_chats: u64,
}

/// What to read: a folder the person chose, the demo archive, or the default place.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TelegramArchiveChoice {
    Path { path: String },
    Demo,
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramCheckIssue {
    pub chat_id: Option<i64>,
    pub folder: String,
    /// `error`, `warning` or `info`.
    pub severity: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramExportResult {
    pub path: String,
    pub records: u64,
    /// Lines that held no record this version knows; they are not in the file.
    pub skipped: u64,
}
