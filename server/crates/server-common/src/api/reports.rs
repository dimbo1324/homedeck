//! The system's reports on itself (Q73 items 1 and 11): typed, so the bot, `hdctl` and any other
//! reader render them their own way. A finding is a fixed code with its numbers, never a
//! sentence, and nothing in a report names a chat, a person or holds a message's text.
//!
//! `GET /v1/reports/morning` and `GET /v1/reports/weekly`, `?fresh=true` building one now.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{QueueDepth, ServiceHealth, SpendingReport, SpendingWeek, UsageRow};

/// A scheduled report's alert (`evt.alert.info`): the code says which report is ready, the bot
/// fetches it through the API.
pub const ALERT_CODE_MORNING: &str = "report_morning";
pub const ALERT_CODE_WEEKLY: &str = "report_weekly";
pub const ALERT_CODE_DISK_LOW: &str = "disk_low";

/// Codes of the morning report's `reasons`.
pub mod reason {
    pub const SERVICE_DOWN: &str = "service_down";
    pub const DISK_LOW: &str = "disk_low";
    pub const DISK_CRITICAL: &str = "disk_critical";
    pub const BACKUP_MISSING: &str = "backup_missing";
    pub const BACKUP_OLD: &str = "backup_old";
    pub const BACKUP_FAILED: &str = "backup_failed";
    pub const RESTORE_CHECK_FAILED: &str = "restore_check_failed";
    pub const RESTORE_CHECK_OLD: &str = "restore_check_old";
    pub const JOBS_FAILED: &str = "jobs_failed";
    pub const PROCESSES_FAILING: &str = "processes_failing";
    pub const QUEUE_BACKLOG: &str = "queue_backlog";
    pub const MODEL_FAILURES: &str = "model_failures";
    pub const COLLECTION_STOPPED: &str = "collection_stopped";
    pub const PART_OFFLINE: &str = "part_offline";
    pub const SPENDING_WARN: &str = "spending_warn";
    pub const SPENDING_LIMIT: &str = "spending_limit";
    pub const MODELS_EXHAUSTED: &str = "models_exhausted";
}

/// Codes of the weekly report's `observations`.
pub mod observation {
    pub const TOO_LITTLE_HISTORY: &str = "too_little_history";
    pub const PROCESS_FAILING: &str = "process_failing";
    pub const PROCESS_SLOWER: &str = "process_slower";
    pub const PROCESS_SLOW: &str = "process_slow";
    pub const FAILURE_NEW: &str = "failure_new";
    pub const TOOL_UNUSED: &str = "tool_unused";
    pub const PRESET_UNUSED: &str = "preset_unused";
    pub const COMMAND_UNUSED: &str = "command_unused";
    pub const FALLBACKS_HIGH: &str = "fallbacks_high";
    pub const TOKENS_UP: &str = "tokens_up";
    pub const DISK_FULL_SOON: &str = "disk_full_soon";
    pub const DATABASE_GROWING: &str = "database_growing";
    pub const BACKUPS_GROWING: &str = "backups_growing";
    pub const MESSAGES_DROPPED: &str = "messages_dropped";
    pub const ANSWERS_RATED_WORSE: &str = "answers_rated_worse";
    pub const LIMIT_HIT_OFTEN: &str = "limit_hit_often";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    Morning,
    Weekly,
}

impl ReportKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Morning => "morning",
            Self::Weekly => "weekly",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "morning" => Some(Self::Morning),
            "weekly" => Some(Self::Weekly),
            _ => None,
        }
    }

    pub fn alert_code(self) -> &'static str {
        match self {
            Self::Morning => ALERT_CODE_MORNING,
            Self::Weekly => ALERT_CODE_WEEKLY,
        }
    }
}

/// The overall verdict of the morning report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Fine,
    Look,
}

/// A fixed code with the numbers that make it concrete: `subject` names the thing (a service,
/// a volume, a process), `value` is the figure (a percent, a count, a ratio).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub code: String,
    pub subject: Option<String>,
    pub value: Option<f64>,
}

impl Finding {
    pub fn new(code: &str, subject: Option<&str>, value: Option<f64>) -> Self {
        Self {
            code: code.to_string(),
            subject: subject.map(str::to_string),
            value,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NameCount {
    pub name: String,
    pub count: i64,
}

// ================================================================================ morning

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MorningReport {
    pub at: Timestamp,
    pub verdict: Verdict,
    pub reasons: Vec<Finding>,
    pub services: Vec<ServiceHealth>,
    pub volumes: Vec<VolumeFigure>,
    pub backup: BackupFigure,
    pub restore_check: RestoreFigure,
    pub failures: FailureFigure,
    /// Only the queues that hold something.
    pub queues: Vec<QueueDepth>,
    pub collected: CollectedFigure,
    /// False when the model gateway's spend log could not be read.
    pub models_known: bool,
    pub models: Vec<UsageRow>,
    /// Today's tokens against the limits; absent when the ledger could not be read.
    #[serde(default)]
    pub spending: Option<SpendingReport>,
    pub next_jobs: Vec<NextJob>,
}

/// One volume behind the data folders; `roles` says which folders live on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VolumeFigure {
    pub volume: String,
    pub roles: Vec<String>,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub free_percent: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BackupFigure {
    pub last_at: Option<Timestamp>,
    pub last_bytes: Option<u64>,
    /// `ok` or `failed`, as the job recorded it; absent when it never ran.
    pub last_result: Option<String>,
    pub kept: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RestoreFigure {
    pub last_at: Option<Timestamp>,
    pub ok: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FailureFigure {
    pub failed_jobs: i64,
    /// Alerts raised in the last 24 hours, by code.
    pub alerts: Vec<NameCount>,
    /// Processes that ended `failed` in the last 24 hours, by name (from the daily figures).
    pub processes: Vec<NameCount>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CollectedFigure {
    pub messages: i64,
    pub chats: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NextJob {
    pub name: String,
    pub at: Timestamp,
}

// ================================================================================ weekly

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeeklyReport {
    pub at: Timestamp,
    pub week_from: Timestamp,
    pub week_to: Timestamp,
    /// Days of figures behind the comparison; fewer than a week and a half makes it unreliable.
    pub history_days: u32,
    pub enough_history: bool,
    pub slowest: Vec<ProcessSpeed>,
    pub slower: Vec<ProcessSpeed>,
    pub failures: Vec<FailureStat>,
    pub new_failures: Vec<FailureStat>,
    pub tools: UsageRanking,
    pub commands: UsageRanking,
    pub presets: UsageRanking,
    pub models: Vec<ModelWeek>,
    #[serde(default)]
    pub ratings: RatingsWeek,
    #[serde(default)]
    pub spending: Vec<SpendingWeek>,
    pub growth: Vec<GrowthLine>,
    pub disk_forecasts: Vec<DiskForecast>,
    pub observations: Vec<Finding>,
}

/// Durations are estimates from fixed buckets: never lower than the truth by more than one
/// bucket's width, and capped at the slowest run seen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessSpeed {
    pub process: String,
    pub label: String,
    pub runs: i64,
    pub p50_ms: u64,
    pub p95_ms: u64,
    pub previous_p95_ms: Option<u64>,
    /// `p95_ms / previous_p95_ms`.
    pub ratio: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FailureStat {
    pub process: String,
    /// The kind of the error as the figures keep it, or empty.
    pub error: String,
    pub count: i64,
    pub runs: i64,
    pub percent: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UsageRanking {
    pub most: Vec<NameCount>,
    /// Known from a catalog and never seen in the figures (only where a catalog exists: presets).
    pub never: Vec<String>,
    /// Seen in earlier weeks, silent this week.
    pub idle: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelWeek {
    pub alias: String,
    pub calls: i64,
    pub failed: i64,
    /// Calls answered by a model other than the alias's usual one.
    pub fallbacks: i64,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub p50_ms: u64,
    pub p95_ms: u64,
    /// Tokens (in and out) per week, averaged over the previous four.
    pub previous_tokens: Option<i64>,
}

/// The owner's thumbs under the agent's answers (Q73 item 10), counted by the week they were
/// given in, this week against the one before. A share is `up / (up + down)` in percent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RatingsWeek {
    pub up: i64,
    pub down: i64,
    pub good_percent: Option<f64>,
    pub previous_up: i64,
    pub previous_down: i64,
    pub previous_good_percent: Option<f64>,
    /// Answers the agent gave this week, rated or not.
    pub answers: i64,
    /// This week's ratings by the alias that wrote the answer and whether the cache gave it.
    pub groups: Vec<RatingGroup>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RatingGroup {
    /// `none` for an answer no model wrote (a cached one, or one that had nothing to read).
    pub alias: String,
    pub cached: bool,
    pub up: i64,
    pub down: i64,
    pub good_percent: Option<f64>,
}

/// `messages_per_week` counts messages dated in the week against the average of the previous
/// four weeks; the others are sizes in bytes now against a week ago.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrowthLine {
    pub subject: String,
    pub current: i64,
    pub previous: Option<i64>,
    pub change_percent: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskForecast {
    pub volume: String,
    pub free_bytes: u64,
    /// Bytes of free space lost per day at the rate of the last weeks; negative when it grows.
    pub lost_per_day: i64,
    /// Days until the volume is full at that rate; absent when free space is not shrinking.
    pub days_left: Option<u32>,
}
