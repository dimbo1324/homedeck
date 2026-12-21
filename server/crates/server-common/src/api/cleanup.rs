//! `GET /v1/cleanup`, `POST /v1/cleanup/prepare`, `POST /v1/cleanup/run` (Q72 item 6): the
//! owner removes all of the system's data or chosen parts. Two steps on purpose: `prepare`
//! says what would go and hands back a single-use token, `run` spends it. Reasons and
//! consequences are fixed codes, never a path, a title or a message.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// What the owner types to remove every target. Compared through [`phrase_matches`].
pub const CLEANUP_PHRASE: &str = "УДАЛИТЬ ВСЁ";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupTarget {
    Database,
    Logs,
    Backups,
    Archive,
    Exports,
}

impl CleanupTarget {
    pub const ALL: [CleanupTarget; 5] = [
        Self::Database,
        Self::Logs,
        Self::Backups,
        Self::Archive,
        Self::Exports,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Database => "database",
            Self::Logs => "logs",
            Self::Backups => "backups",
            Self::Archive => "archive",
            Self::Exports => "exports",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|target| target.as_str() == text.trim())
    }

    /// What removing the target does, as a fixed code.
    pub fn effect(self) -> &'static str {
        match self {
            Self::Database => "search_and_analytics_emptied",
            Self::Logs => "log_archives_removed",
            Self::Backups => "backups_removed",
            Self::Archive => "collected_history_removed",
            Self::Exports => "exports_removed",
        }
    }
}

/// The codes of [`CleanupPlan::consequences`]; the clients turn each into a sentence.
pub mod consequence {
    pub const DATABASE_IS_REBUILT_FROM_ARCHIVE: &str = "database_is_rebuilt_from_archive";
    pub const SEARCH_EMPTY_UNTIL_REINDEXED: &str = "search_empty_until_reindexed";
    pub const ENRICHMENT_IS_REDONE: &str = "enrichment_is_redone";
    pub const DIGESTS_AND_CONVERSATIONS_LOST: &str = "digests_and_conversations_lost";
    pub const SEARCH_LOSES_OLD_MESSAGES: &str = "search_loses_old_messages";
    pub const OLD_MESSAGES_ONLY_IN_DATABASE: &str = "old_messages_only_in_database";
    pub const COLLECTION_RESTARTS_FROM_TELEGRAM: &str = "collection_restarts_from_telegram";
    pub const COLLECTOR_RESTARTS: &str = "collector_restarts";
    pub const NO_BACKUP_LEFT: &str = "no_backup_left";
    pub const NO_WAY_BACK: &str = "no_way_back";
    pub const OLD_LOGS_LOST: &str = "old_logs_lost";
    pub const CONTAINER_LOGS_STAY: &str = "container_logs_stay";
    pub const EXPORTS_LOST: &str = "exports_lost";
}

/// Upper case, one space between words, `Ё` as `Е`: what the owner types on a phone keyboard
/// is accepted as long as the words are right.
pub fn normalise_phrase(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
        .replace('Ё', "Е")
}

pub fn phrase_matches(typed: &str) -> bool {
    normalise_phrase(typed) == normalise_phrase(CLEANUP_PHRASE)
}

/// One target as it stands. `error` is a fixed reason when it could not be measured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupTargetView {
    pub target: CleanupTarget,
    pub bytes: u64,
    /// Messages for the database, chat folders for the archive, backup sets for backups and
    /// log archives, files for exports.
    pub items: u64,
    pub effect: String,
    #[serde(default)]
    pub error: Option<String>,
}

/// `GET /v1/cleanup`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupOverview {
    pub targets: Vec<CleanupTargetView>,
    /// A cleanup, a backup or a restore check is running now.
    pub busy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupPrepareRequest {
    pub targets: Vec<CleanupTarget>,
}

/// What `prepare` promises. The token is valid for ten minutes, once, for the caller that
/// asked and exactly these targets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupPlan {
    pub token: String,
    pub expires_at: Timestamp,
    pub remove: Vec<CleanupTargetView>,
    pub keep: Vec<CleanupTargetView>,
    pub consequences: Vec<String>,
    pub needs_phrase: bool,
    /// [`CLEANUP_PHRASE`] when `needs_phrase`.
    pub phrase: Option<String>,
    /// Storage parts that are not attached: what they hold stays, the plan says so.
    #[serde(default)]
    pub offline_parts: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupRunRequest {
    pub token: String,
    #[serde(default)]
    pub phrase: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupStepResult {
    pub target: CleanupTarget,
    /// `ok`, `failed`, `skipped`.
    pub outcome: String,
    pub items: u64,
    pub bytes: u64,
    /// A fixed reason when not `ok`: `io_error`, `database_error`, `bus_error`,
    /// `collector_unavailable`, `collector_refused`, `collector_busy`, `timeout`.
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupResult {
    /// `ok`, `partial` (some step failed), `failed` (every step did).
    pub outcome: String,
    pub steps: Vec<CleanupStepResult>,
    pub took_s: f64,
    /// Storage parts that were not attached, so what they hold stayed.
    #[serde(default)]
    pub offline_parts: Vec<u32>,
}

#[cfg(test)]
mod tests;
