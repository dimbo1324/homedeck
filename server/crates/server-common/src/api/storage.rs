//! `GET /v1/storage`, `POST /v1/storage/switch/prepare`, `POST /v1/storage/switch/run`
//! (docs/storage-parts.md): which parts there are and what each holds, and the owner's two-step
//! switch of what is written where. No title, no name and no path of a chat: a part is a number,
//! the host folder the owner gave it and counts.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// The alert raised when a part that was online is not, and again when it is back.
pub const ALERT_CODE_PART_OFFLINE: &str = "storage_part_offline";

/// What a part can be active for, as the registry and the API name it.
pub const STORAGE_KINDS: [&str; 3] = ["archive", "backups", "exports"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoragePartView {
    pub number: u32,
    pub host_path: String,
    pub attached: bool,
    /// Attached and its folder is there now (what this answer saw).
    pub online: bool,
    /// The kinds written to this part now: `archive`, `backups`, `exports`.
    pub active_for: Vec<String>,
    pub opened_at: Option<Timestamp>,
    pub chats: i64,
    pub messages: i64,
    pub bytes: i64,
    pub first_at: Option<Timestamp>,
    pub last_at: Option<Timestamp>,
    /// When the numbers above were counted; the registry's fields are always current.
    pub last_seen_at: Option<Timestamp>,
    /// Since when a part that was online is not.
    pub offline_since: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageOverview {
    pub installation: String,
    pub parts: Vec<StoragePartView>,
    /// True while a switch, a backup, a check or a cleanup runs.
    pub busy: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageSwitchPrepareRequest {
    pub number: u32,
    /// Which kinds move; empty means all three.
    #[serde(default)]
    pub only: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageSwitchPlan {
    pub token: String,
    pub expires_at: Timestamp,
    pub number: u32,
    pub kinds: Vec<String>,
    pub consequences: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageSwitchRunRequest {
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageSwitchResult {
    /// `ok`, `partial` (some kind did not move), `failed`.
    pub outcome: String,
    pub number: u32,
    pub steps: Vec<StorageSwitchStep>,
    pub took_s: f64,
    /// The archive step got no answer in time: the collector may still be copying and will
    /// write the registry itself when it ends. The steps after it were not run.
    #[serde(default)]
    pub collector_may_finish: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageSwitchStep {
    pub kind: String,
    /// `ok`, `failed` or `not_run`; `reason` is a fixed code when it was not ok.
    pub outcome: String,
    pub reason: Option<String>,
    /// The archive step only: chat folders opened in the new part, files and bytes copied.
    pub chats: u64,
    pub files: u64,
    pub bytes: u64,
}

#[cfg(test)]
mod tests;
