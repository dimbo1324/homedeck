//! The HTTP contracts of the control API and the agent: the bodies `hdctl` sends and reads,
//! and that the Python bot mirrors (`server/contracts/http/`). One definition, three clients.
//!
//! Every request carries `Authorization: Bearer <internal_token>` and `X-Actor`
//! (`tg:<id>`, `cli`, `mcp`, `system`), which is what the audit log records. Dangerous
//! actions additionally require `"confirm": true` in their body; the bot only sends it after
//! the owner pressed a confirmation button within 60 s (spec §6.12).

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::DigestMode;
use crate::events::DigestStatus;

mod cleanup;
mod export;
mod ratings;
mod reports;
mod selfcheck;
mod spending;
mod storage;

pub use cleanup::*;
pub use export::*;
pub use ratings::*;
pub use reports::*;
pub use selfcheck::*;
pub use spending::*;
pub use storage::*;

pub const HEADER_ACTOR: &str = "x-actor";
pub const HEADER_CHANNEL: &str = "x-channel";

/// The body of every error response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiError {
    /// `unauthorized`, `forbidden`, `not_found`, `bad_request`, `conflict`,
    /// `confirmation_required`, `collector_unavailable`, `upstream`, `insufficient_storage`,
    /// `internal`.
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Confirm {
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Accepted {
    pub accepted: bool,
    pub detail: Option<String>,
    /// For work that runs elsewhere: the job's event id.
    pub job_id: Option<String>,
}

// ===================================================================== control API: status

/// `GET /v1/status` (spec §6.12 `/status`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusReport {
    pub at: Timestamp,
    /// The server's version (`server_common::version::VERSION`); empty from a server that
    /// does not say.
    #[serde(default)]
    pub version: String,
    pub uptime_s: i64,
    pub services: Vec<ServiceHealth>,
    pub collector: Option<crate::ctl::CollectorStatus>,
    /// When the collector's status was last heard.
    pub collector_seen_at: Option<Timestamp>,
    pub queues: Vec<QueueDepth>,
    pub disk: Option<DiskUsage>,
    pub gpu: GpuState,
    /// The last wake-up, if the machine was down since the control API last ran.
    pub last_wake: Option<WakeSummary>,
    pub failed_jobs_24h: i64,
}

/// One secret's state from the daily check (`GET /v1/secrets`). Only the name and a verdict:
/// `valid`, `rejected`, `not_set` or `unknown`; never the secret itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretView {
    pub name: String,
    pub verdict: String,
    /// When the verdict last changed.
    pub since: Option<String>,
    /// The expiry date the owner wrote in `[secrets.expires]`.
    pub expires_on: Option<String>,
    pub days_left: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretsReport {
    pub checked_at: Option<Timestamp>,
    pub secrets: Vec<SecretView>,
}

/// The bot's own check of its token (`POST /v1/secrets/bot-token`): `valid`, `rejected` or
/// `unknown`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotTokenReport {
    pub verdict: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceHealth {
    pub service: String,
    pub last_heartbeat: Option<Timestamp>,
    /// `up`, `late` (no heartbeat for 60 s), `down` (180 s), `unknown`.
    pub state: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueDepth {
    pub stream: String,
    pub consumer: String,
    pub pending: u64,
    pub ack_pending: u64,
    pub redelivered: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskUsage {
    pub path: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuState {
    /// Who holds the GPU lock right now, if anyone.
    pub holder: Option<String>,
    pub night_window: String,
    pub in_night_window: bool,
}

/// The wake-up summary (spec F-SCH-3), also sent to the bot as an alert.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WakeSummary {
    pub at: Timestamp,
    pub down_since: Timestamp,
    pub downtime_s: i64,
    pub chats_catching_up: usize,
    pub missed_jobs: Vec<MissedJob>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissedJob {
    pub name: String,
    pub missed_runs: u32,
    /// `run_once`, `skip`, `run_all`.
    pub misfire: String,
    /// What was done about it: `ran`, `skipped`, `too_old`.
    pub action: String,
}

// ====================================================================== control API: chats

/// One source as the bot lists it: the library entry merged with what the archive,
/// the database and the collector know.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatView {
    /// The `chats.toml` reference, with an invitation hash replaced by `+…`.
    pub reference: String,
    pub name: Option<String>,
    pub chat_id: Option<i64>,
    pub title: Option<String>,
    pub username: Option<String>,
    /// `channel`, `supergroup`, `group`.
    pub kind: Option<String>,
    pub enabled: bool,
    pub local_only: bool,
    pub tags: Vec<String>,
    pub lang_hint: Option<String>,
    pub messages: i64,
    pub first_at: Option<Timestamp>,
    pub last_at: Option<Timestamp>,
    pub phase: Option<String>,
    pub paused: bool,
    /// Seconds between the newest archived message and now, when the chat is live.
    pub lag_s: Option<i64>,
    pub resolution: Option<String>,
}

/// `POST /v1/chats` (spec S1: `/add @uy_bancos`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddChat {
    /// `@username`, `https://t.me/name`, `https://t.me/+hash`, or a numeric id.
    pub reference: String,
    pub name: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// `None`: true for an invitation link (a private chat), false otherwise.
    pub local_only: Option<bool>,
    pub lang_hint: Option<String>,
}

/// `PATCH /v1/chats/{key}`; `key` is a chat id, a reference or a library name.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateChat {
    pub enabled: Option<bool>,
    pub local_only: Option<bool>,
    pub tags: Option<Vec<String>>,
    pub lang_hint: Option<String>,
    pub name: Option<String>,
}

/// `POST /v1/collector/trim`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrimRequest {
    pub percent: u8,
    pub chat: Option<String>,
    #[serde(default)]
    pub confirm: bool,
}

/// `POST /v1/collector/check`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CheckRequest {
    #[serde(default)]
    pub repair: bool,
}

/// `POST /v1/chats/{key}/recheck`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecheckRequest {
    pub days: Option<u32>,
}

// ================================================================= control API: telegram

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginStart {
    pub phone: String,
}

/// The bot sends the code with separators (`1 2 3 4 5`), since Telegram voids a code
/// that is itself sent as a message; the control API removes them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginCode {
    pub code: String,
}

/// Only `hdctl` sends this; the bot never asks for the second password (F-COL-5).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginPassword {
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginState {
    /// `code_sent`, `password_needed`, `signed_in`, `failed`. With a `problem` the first two
    /// mean that the same input is asked for again.
    pub step: String,
    /// The collector's word for what went wrong: `wrong_code`, `flood_wait`, …
    pub problem: Option<String>,
    /// With the problem `flood_wait`: how long Telegram asks to wait.
    pub wait_seconds: Option<u32>,
}

// ================================================================== control API: digests

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestView {
    pub id: i64,
    pub status: DigestStatus,
    pub target: String,
    pub period_from: Timestamp,
    pub period_to: Timestamp,
    pub content_md: Option<String>,
    pub items: Vec<DigestItemView>,
    pub model: Option<String>,
    pub created_at: Timestamp,
    pub decided_at: Option<Timestamp>,
    pub publish_at: Option<Timestamp>,
    pub published_ids: Vec<i64>,
    pub telegraph_url: Option<String>,
    /// The heading of `content_md`; absent while the digest is being built.
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestItemView {
    pub no: u32,
    pub rubric: String,
    pub title: String,
    pub body: String,
    pub links: Vec<String>,
    pub score: f64,
    pub removed: bool,
}

/// `POST /v1/digests`: build a draft now (spec `/digest [period] [channel]`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BuildDigest {
    /// Words such as `week`, `last 3 days`, `прошлая неделя`; default: the last 7 days.
    pub period: Option<String>,
    pub target: Option<String>,
    #[serde(default)]
    pub chat_tags: Vec<String>,
    #[serde(default)]
    pub chats: Vec<String>,
    pub style: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewriteDigest {
    pub item_no: Option<u32>,
    pub instructions: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditDigest {
    pub content_md: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestFeedback {
    pub item_no: u32,
    /// `up` or `down`.
    pub verdict: String,
}

/// What the bot reports after it posted an approved digest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestPublished {
    pub message_ids: Vec<i64>,
    pub telegraph_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestModeView {
    pub mode: DigestMode,
    pub auto_publish_after_hours: u32,
}

/// `PUT /v1/digests/mode`. Without hours the present value stays.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestModeUpdate {
    pub mode: DigestMode,
    pub auto_publish_after_hours: Option<u32>,
    /// Needed to switch to automatic publication.
    #[serde(default)]
    pub confirm: bool,
}

/// The digest as Telegram HTML parts, ready for the Bot API (≤ 4096 characters each).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestRendering {
    pub parts_html: Vec<String>,
    /// A long digest also gets a Telegraph page; these are its nodes (Telegraph's format).
    pub telegraph_title: Option<String>,
    pub telegraph_nodes: Option<Value>,
}

// ===================================================================== control API: other

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobView {
    pub name: String,
    pub cron: String,
    pub timezone: String,
    pub enabled: bool,
    pub misfire: String,
    pub last_run_at: Option<Timestamp>,
    pub next_run_at: Option<Timestamp>,
    pub last_result: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReindexRequest {
    pub chat: Option<String>,
    pub from: Option<String>,
}

/// One zip of a backup: it opens alone, whatever the others are.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupVolumeView {
    pub number: u32,
    pub file: String,
    pub bytes: u64,
    pub sha256: String,
}

/// `POST /v1/backup`: the database backup and, after it, the archive of the logs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupResult {
    /// The folder's name, `YYYY-MM-DDTHH-MM-SSZ` (UTC).
    pub id: String,
    pub folder: String,
    pub volumes: Vec<BackupVolumeView>,
    pub pieces: usize,
    pub rows: u64,
    /// The volumes' total.
    pub bytes: u64,
    pub took_s: f64,
    /// Database backups left after retention.
    pub kept: usize,
    pub logs: LogArchiveResult,
}

/// What the log archive did: `ok`, `skipped` (nothing new, or no Docker proxy) or `failed`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogArchiveResult {
    pub outcome: String,
    pub id: Option<String>,
    pub folder: Option<String>,
    pub volumes: usize,
    pub files: usize,
    pub lines: u64,
    pub bytes: u64,
    pub kept: usize,
    /// Why it was skipped or failed.
    pub reason: Option<String>,
}

/// One backup folder, read from its `manifest.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSummary {
    pub id: String,
    pub started_at: Timestamp,
    pub finished_at: Timestamp,
    pub volumes: usize,
    pub bytes: u64,
    pub server_version: String,
}

/// `GET /v1/backups`, the newest first.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BackupList {
    pub postgres: Vec<BackupSummary>,
    pub logs: Vec<BackupSummary>,
}

/// `POST /v1/backup/check`: no `id` checks the newest database backup.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BackupCheckRequest {
    pub id: Option<String>,
}

/// The outcome of restoring a backup into a throwaway database. `failures` says what is
/// wrong, one line each (a volume, a piece, a table), never a row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupCheckResult {
    pub id: String,
    pub ok: bool,
    pub volumes: usize,
    pub pieces: usize,
    pub tables: usize,
    pub rows: u64,
    pub took_s: f64,
    pub failures: Vec<String>,
}

/// `GET /v1/media/queues` (spec `/media`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaQueues {
    pub queues: Vec<QueueDepth>,
    /// `(media type, status) → count` from `message_media`.
    pub by_status: Vec<MediaStatusCount>,
    pub links_by_status: Vec<MediaStatusCount>,
    pub recent_errors: Vec<RecentError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaStatusCount {
    pub kind: String,
    /// `pending`, `deferred`, `done`, `failed`, `skipped`; a link also has its own.
    pub status: String,
    pub count: i64,
    /// Why files wait, for `deferred` only: `night_window`, or the reason stored with them.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentError {
    pub at: Timestamp,
    pub stage: String,
    pub key: String,
    pub error: String,
}

/// `GET /v1/usage?period=day|week` (spec `/usage`), from LiteLLM's spend log.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageReport {
    pub from: Timestamp,
    pub to: Timestamp,
    pub rows: Vec<UsageRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageRow {
    pub provider: String,
    pub model_group: String,
    pub requests: i64,
    pub prompt_tokens: i64,
    pub completion_tokens: i64,
    pub failures: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterestsView {
    pub threshold: f32,
    pub topics: Vec<InterestTopicView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterestTopicView {
    pub name: String,
    pub description: String,
    pub positive: Vec<String>,
    pub negative: Vec<String>,
    /// Examples added from feedback buttons, beside the ones in `interests.toml`.
    pub learned_positive: usize,
    pub learned_negative: usize,
}

/// `POST /v1/interests/examples`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddInterestExample {
    pub topic: String,
    pub text: String,
    /// `positive` or `negative`.
    pub polarity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogLines {
    pub service: String,
    pub lines: Vec<String>,
}

/// The body of `PATCH /v1/settings` (only what the bot may change); an absent field stays.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SettingsPatch {
    pub digest_mode: Option<DigestMode>,
    pub auto_publish_after_hours: Option<u32>,
    pub default_target: Option<String>,
    pub relevance_threshold: Option<f32>,
    /// Needed to switch to automatic publication.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsView {
    pub timezone: String,
    pub digest_mode: DigestMode,
    pub auto_publish_after_hours: u32,
    pub default_target: String,
    pub relevance_threshold: f32,
    pub schedules: Vec<JobView>,
}

/// `POST /v1/audit`: what the bot reports itself, e.g. a stranger it ignored.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditRecord {
    pub action: String,
    #[serde(default)]
    pub params: Value,
    pub result: String,
}

// ==================================================================================== agent

/// `POST /v1/ask` (spec S3, `/ask`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskRequest {
    pub question: String,
    /// Words for a period, fixed for the whole answer.
    pub period: Option<String>,
    #[serde(default)]
    pub chats: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Continue an earlier conversation.
    pub conversation_id: Option<String>,
    /// Skip the semantic answer cache.
    #[serde(default)]
    pub fresh: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AskResponse {
    pub conversation_id: String,
    /// The stored answer, which `POST /v1/answers/{id}/rating` rates.
    pub answer_id: i64,
    /// Markdown with `[n]` markers that refer to `citations`.
    pub answer_md: String,
    pub citations: Vec<Citation>,
    /// Markers the model wrote that no tool returned: shown as a warning, never as a link.
    pub unverified_citations: Vec<String>,
    pub model: String,
    pub cached: bool,
    pub tool_calls: usize,
    pub took_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Citation {
    pub n: u32,
    pub chat_id: i64,
    pub msg_id: i64,
    pub chat_title: String,
    pub date: Timestamp,
    pub link: Option<String>,
    pub snippet: String,
}

/// `POST /v1/tools/{name}`: the same tools the agent and MCP use, for the bot and `hdctl`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallRequest {
    #[serde(default)]
    pub args: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCallResponse {
    pub tool: String,
    pub result: Value,
    pub truncated: bool,
    pub took_ms: u64,
}

/// One search hit as `search_messages` returns it (spec F-SR-4).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub chat_id: i64,
    pub chat_title: String,
    pub msg_id: i64,
    pub date: Timestamp,
    /// The matching fragment, with matches wrapped in `«…»`.
    pub snippet: String,
    pub link: Option<String>,
    /// Whether the link opens for anyone; otherwise only for a member of the chat.
    #[serde(default)]
    pub link_public: bool,
    /// `text`, `voice`, `photo`, `link`, `document`.
    pub kind: String,
    pub copies: i64,
    pub copy_chats: i64,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchPage {
    pub hits: Vec<SearchHit>,
    pub total_estimate: Option<i64>,
    pub period: Option<ResolvedPeriodView>,
    pub took_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedPeriodView {
    pub from: Timestamp,
    pub to: Timestamp,
    pub label: String,
}

/// One item of `hot_topics` (spec §6.8).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotItem {
    /// `thread`, `topic`, `dup_cluster`.
    pub item_type: String,
    pub item_id: String,
    pub title: String,
    pub score: f64,
    pub messages: i64,
    pub authors: i64,
    pub chats: Vec<String>,
    pub z_trend: Option<f64>,
    pub sample_links: Vec<String>,
}
