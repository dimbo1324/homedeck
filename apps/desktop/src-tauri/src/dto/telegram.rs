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

impl From<homedeck_chats::integrity::CheckIssue> for TelegramCheckIssue {
    fn from(issue: homedeck_chats::integrity::CheckIssue) -> Self {
        Self {
            chat_id: issue.chat_id,
            folder: issue.folder,
            severity: issue.severity.as_str().to_string(),
            message: issue.message,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramExportResult {
    pub path: String,
    pub records: u64,
    /// Lines that held no record this version knows; they are not in the file.
    pub skipped: u64,
}

// --- The collector (Q69, stage T5) -------------------------------------------------

/// What the running collector is doing. Mirrors `homedeck_telegram::ServiceStatus` with
/// plain strings, so the webview needs no knowledge of the engine's enums.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TelegramCollectorStatus {
    /// `not_configured`, `need_login`, `starting`, `running`, `paused`, `stopping`,
    /// `stopped` or `error`.
    pub state: String,
    pub chats: Vec<TelegramCollectorChat>,
    pub disk: Option<TelegramDiskView>,
    pub flood_waits: Vec<TelegramFloodWait>,
    pub warnings: Vec<String>,
    /// The last lookup of every enabled library entry.
    pub library: Vec<TelegramLibraryLookup>,
    /// Every enabled entry was looked up at least once since the collector started.
    pub library_synced: bool,
}

/// One library entry's lookup, matched to [`TelegramLibraryEntry`] by `reference`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramLibraryLookup {
    pub reference: String,
    /// `found`, `need_to_join`, `not_found`, `ambiguous`, `not_a_chat` or `lookup_failed`.
    pub status: String,
    pub chat_id: Option<i64>,
}

impl TelegramCollectorStatus {
    pub fn from_service(status: &homedeck_telegram::ServiceStatus) -> Self {
        use homedeck_telegram::RunState;
        let state = match status.state {
            RunState::NotConfigured => "not_configured",
            RunState::NeedLogin => "need_login",
            RunState::Starting => "starting",
            RunState::Running => "running",
            RunState::Paused => "paused",
            RunState::Stopping => "stopping",
            RunState::Stopped => "stopped",
            RunState::Error => "error",
        };
        Self {
            state: state.to_string(),
            chats: status
                .chats
                .iter()
                .map(TelegramCollectorChat::from_status)
                .collect(),
            disk: status.disk.as_ref().map(|disk| TelegramDiskView {
                free_bytes: disk.free_bytes,
                low_bytes: disk.low_bytes,
                high_bytes: disk.high_bytes,
            }),
            flood_waits: status
                .flood_waits
                .iter()
                .map(|(chat_id, seconds)| TelegramFloodWait {
                    chat_id: *chat_id,
                    seconds: *seconds,
                })
                .collect(),
            warnings: status.warnings.clone(),
            library: status
                .library
                .iter()
                .map(|lookup| TelegramLibraryLookup {
                    reference: lookup.reference.clone(),
                    status: lookup.status.to_string(),
                    chat_id: lookup.chat_id,
                })
                .collect(),
            library_synced: status.library_synced,
        }
    }

    pub fn idle(state: &str) -> Self {
        Self {
            state: state.to_string(),
            chats: Vec::new(),
            disk: None,
            flood_waits: Vec::new(),
            warnings: Vec::new(),
            library: Vec::new(),
            library_synced: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TelegramCollectorChat {
    pub chat_id: i64,
    pub title: String,
    /// The phase the chat's own `state.json` records: `live`, `backfill`, `paused`, ...
    pub phase: String,
    pub last_id: i64,
    pub records: u64,
    pub newest: Option<i64>,
    pub oldest: Option<i64>,
    pub paused: bool,
    /// A short code, never a message or a name.
    pub error: Option<String>,
    /// `running`, `waiting`, `paused`, `disk_stopped`, `retrying`, `done`, `no_access`,
    /// `idle`.
    pub backfill_kind: String,
    pub backfill_progress: Option<f64>,
    pub backfill_month: Option<String>,
    /// UTC seconds of the last comparison with Telegram.
    pub last_recheck: Option<i64>,
}

impl TelegramCollectorChat {
    fn from_status(chat: &homedeck_telegram::ChatStatus) -> Self {
        use homedeck_telegram::BackfillKind;
        let backfill_kind = match chat.backfill.kind {
            BackfillKind::Running => "running",
            BackfillKind::Waiting => "waiting",
            BackfillKind::Paused => "paused",
            BackfillKind::DiskStopped => "disk_stopped",
            BackfillKind::Retrying => "retrying",
            BackfillKind::Done => "done",
            BackfillKind::NoAccess => "no_access",
            BackfillKind::Idle => "idle",
        };
        Self {
            chat_id: chat.chat_id,
            title: chat.title.clone(),
            phase: chat.phase.clone(),
            last_id: chat.last_id,
            records: chat.records,
            newest: chat.newest_date.map(|date| date.0),
            oldest: chat.oldest_date.map(|date| date.0),
            paused: chat.paused,
            error: chat.error.clone(),
            backfill_kind: backfill_kind.to_string(),
            backfill_progress: chat.backfill.progress,
            backfill_month: chat.backfill.month.clone(),
            last_recheck: chat.last_recheck_at.map(|date| date.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramDiskView {
    pub free_bytes: u64,
    pub low_bytes: u64,
    pub high_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramFloodWait {
    pub chat_id: i64,
    pub seconds: u32,
}

/// A `telegram:login` event: which step the sign-in is waiting for, and a short problem
/// code when the last attempt failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramLoginEvent {
    /// `need_phone`, `need_code`, `need_password` or `authorized`.
    pub step: String,
    pub problem: Option<String>,
    pub wait_seconds: Option<u32>,
}

/// A `telegram:log` event. Never carries a message's text, a person's name, a phone
/// number or an invitation hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramLogEvent {
    /// `info`, `warning` or `error`.
    pub level: String,
    pub component: String,
    pub chat_id: Option<i64>,
    pub message: String,
}

/// What the module needs to know about the account. The rest of `telegram.json` is the
/// engine's own business until a settings editor exists; the secret half never crosses the
/// IPC boundary as a value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramSettingsView {
    /// The account's own `api_id`, `0` when it is not set.
    pub api_id: i64,
    pub api_hash_stored: bool,
    /// Whether the OS credential store could be reached at all.
    pub credential_store_ok: bool,
    /// Whether collection starts with the application.
    pub collection_enabled: bool,
    pub media: TelegramMediaSettings,
}

/// Media downloads (off by default; guide §8.10). `types` are words of
/// `homedeck_telegram::settings::MEDIA_TYPES`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelegramMediaSettings {
    pub enabled: bool,
    pub types: Vec<String>,
    pub max_file_mb: u64,
}

/// One group or channel of the account, for adding it to the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramDialog {
    pub chat_id: i64,
    /// `group`, `supergroup`, `channel` or another word of the engine's dialog kinds.
    pub kind: String,
    pub title: String,
    pub username: Option<String>,
    /// What to add to the library for this dialog: `@username`, else the numeric id.
    pub reference: String,
    pub in_library: bool,
}

/// What a trim removes, or would remove.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramTrimSummary {
    pub applied: bool,
    pub percent: u8,
    pub records: u64,
    pub parts: u64,
    pub bytes: u64,
    pub chats: Vec<TelegramTrimChat>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramTrimChat {
    pub chat_id: i64,
    pub title: String,
    pub records: u64,
}

/// A setting of ChatImport that is not taken over, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramImportSkipped {
    pub key: String,
    pub reason: String,
}

/// What importing ChatImport's settings would do, or did. `api_hash` says only whether one
/// was found: its value never crosses the IPC boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramImportPreview {
    pub source: String,
    pub applied: bool,
    pub imported: Vec<String>,
    pub skipped: Vec<TelegramImportSkipped>,
    pub api_hash: bool,
    pub library: Option<String>,
    pub library_entries: u64,
    pub library_kept: bool,
    pub archive_root: Option<String>,
}

/// One entry of `chats.toml`, with its invitation hash hidden.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TelegramLibraryEntry {
    /// Position in the file. Editing by position keeps the frontend from ever holding an
    /// invitation hash, which [`TelegramLibraryEntry::reference`] never contains.
    pub index: usize,
    pub reference: String,
    pub name: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TelegramLibraryAction {
    Enable,
    Disable,
}
