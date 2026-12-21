//! `server.toml`: the owner's settings. Not a secret, and never holds one (spec §9.2.5).
//! Every section has defaults, so a missing file or a missing section still starts.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{CommonError, Result};

mod retention;
mod secrets;
mod spending;
mod storage;

pub use retention::{DEFAULT_LINK_PAGES_DAYS, RetentionConfig};
pub use secrets::{DEFAULT_WARN_DAYS, SECRET_NAMES, SecretsConfig};
pub use spending::{
    DAY_ZONE_OWNER, DAY_ZONE_UTC, DEFAULT_EXHAUSTED_AFTER_FALLBACKS, DEFAULT_WARN_PERCENT,
    SpendingConfig,
};
pub use storage::StorageConfig;

pub const DEFAULT_TIMEZONE: &str = "America/Montevideo";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub owner: OwnerConfig,
    pub digest: DigestConfig,
    pub hot: HotConfig,
    pub relevance: RelevanceConfig,
    pub gpu: GpuConfig,
    pub linker: LinkerConfig,
    pub search: SearchConfig,
    pub agent: AgentConfig,
    pub mcp: McpConfig,
    pub schedules: Vec<ScheduleOverride>,
    pub backup: BackupConfig,
    pub retention: RetentionConfig,
    pub secrets: SecretsConfig,
    pub storage: StorageConfig,
    pub spending: SpendingConfig,
    pub logging: crate::logging::LoggingConfig,
}

impl ServerConfig {
    /// Reads `server.toml`. A missing file is the defaults; a file that does not parse is
    /// an error, since silently running on defaults would e.g. drop the owner list.
    pub fn load(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(source) => {
                return Err(CommonError::ReadFile {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };
        let config: Self = toml::from_str(&text)
            .map_err(|error| CommonError::Config(format!("{}: {error}", path.display())))?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<()> {
        if jiff::tz::TimeZone::get(&self.owner.timezone).is_err() {
            return Err(CommonError::Config(format!(
                "owner.timezone `{}` is not an IANA zone",
                self.owner.timezone
            )));
        }
        if self
            .mcp
            .allowed_hosts
            .iter()
            .all(|host| host.trim().is_empty())
        {
            return Err(CommonError::Config(
                "mcp.allowed_hosts must name at least one host".to_string(),
            ));
        }
        if !(0.0..=1.0).contains(&self.relevance.threshold) {
            return Err(CommonError::Config(
                "relevance.threshold must be between 0 and 1".to_string(),
            ));
        }
        if self.digest.top_n == 0 || self.digest.max_per_chat == 0 {
            return Err(CommonError::Config(
                "digest.top_n and digest.max_per_chat must be at least 1".to_string(),
            ));
        }
        self.storage.validate()?;
        self.spending.validate()?;
        self.retention.validate()?;
        self.secrets.validate()?;
        self.backup.validate()
    }

    /// The owner's zone, for schedules and for what a person reads. Storage is UTC.
    pub fn timezone(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::get(&self.owner.timezone).unwrap_or(jiff::tz::TimeZone::UTC)
    }

    /// The zone whose midnight starts the spending guard's day (`[spending] day_zone`).
    pub fn spending_zone(&self) -> jiff::tz::TimeZone {
        self.spending.zone(&self.timezone())
    }

    /// Database backups kept: `[retention] backups`, else `[backup] keep`.
    pub fn backups_kept(&self) -> usize {
        self.retention.backups.unwrap_or(self.backup.keep)
    }

    /// Log archives kept (0 is all): `[retention] log_archives`, else `[backup] keep_logs`.
    pub fn log_archives_kept(&self) -> usize {
        self.retention.log_archives.unwrap_or(self.backup.keep_logs)
    }

    pub fn is_owner(&self, telegram_id: i64) -> bool {
        self.owner.telegram_ids.contains(&telegram_id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnerConfig {
    pub telegram_ids: Vec<i64>,
    pub timezone: String,
}

impl Default for OwnerConfig {
    fn default() -> Self {
        Self {
            telegram_ids: Vec::new(),
            timezone: DEFAULT_TIMEZONE.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DigestMode {
    #[default]
    Manual,
    Auto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DigestConfig {
    pub mode: DigestMode,
    pub auto_publish_after_hours: u32,
    pub default_target: String,
    pub top_n: usize,
    pub max_per_chat: usize,
    /// Messages per item handed to the model, closest to the cluster's centroid first.
    pub central_messages: usize,
    /// MMR's balance between relevance and diversity.
    pub mmr_lambda: f32,
    pub schedule: Vec<DigestSchedule>,
}

impl Default for DigestConfig {
    fn default() -> Self {
        Self {
            mode: DigestMode::Manual,
            auto_publish_after_hours: 6,
            default_target: String::new(),
            top_n: 7,
            max_per_chat: 3,
            central_messages: 20,
            mmr_lambda: 0.7,
            schedule: vec![DigestSchedule::default()],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DigestSchedule {
    pub name: String,
    /// Six fields, with seconds: `sec min hour day-of-month month day-of-week`.
    pub cron: String,
    pub period_days: u32,
    pub chats_tags: Vec<String>,
    /// Empty: `digest.default_target`.
    pub target: String,
    pub enabled: bool,
}

impl Default for DigestSchedule {
    fn default() -> Self {
        Self {
            name: "weekly".to_string(),
            cron: "0 0 10 * * Sun".to_string(),
            period_days: 7,
            chats_tags: Vec::new(),
            target: String::new(),
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HotConfig {
    pub weights: HotWeights,
    pub penalties: HotPenalties,
    /// Equal earlier periods a trend's z-score is measured against (spec §6.8: 8 weeks).
    pub trend_weeks: u32,
}

impl Default for HotConfig {
    fn default() -> Self {
        Self {
            weights: HotWeights::default(),
            penalties: HotPenalties::default(),
            trend_weeks: 8,
        }
    }
}

/// Spec §6.8: `score = w1·ln(1+msgs) + … + w9·relevance − penalties`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct HotWeights {
    pub msgs: f64,
    pub authors: f64,
    pub replies: f64,
    pub views: f64,
    pub forwards: f64,
    pub reactions: f64,
    pub spread: f64,
    pub trend: f64,
    pub relevance: f64,
}

impl Default for HotWeights {
    fn default() -> Self {
        Self {
            msgs: 1.0,
            authors: 1.5,
            replies: 1.0,
            views: 0.5,
            forwards: 0.5,
            reactions: 0.5,
            spread: 1.0,
            trend: 1.0,
            relevance: 2.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct HotPenalties {
    pub spam: f64,
    pub service: f64,
    pub stickers_only: f64,
}

impl Default for HotPenalties {
    fn default() -> Self {
        Self {
            spam: 3.0,
            service: 5.0,
            stickers_only: 5.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct RelevanceConfig {
    pub threshold: f32,
}

impl Default for RelevanceConfig {
    fn default() -> Self {
        Self { threshold: 0.45 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuConfig {
    /// `HH:MM-HH:MM` in the owner's zone; may wrap midnight.
    pub night_window: String,
    pub voice_max_minutes_daytime: u32,
}

impl Default for GpuConfig {
    fn default() -> Self {
        Self {
            night_window: "01:00-07:00".to_string(),
            voice_max_minutes_daytime: 20,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkerConfig {
    pub timeout_s: u64,
    pub max_bytes: u64,
    pub max_redirects: u32,
    pub per_domain_interval_s: f64,
    pub max_text_chars: usize,
    pub js_fallback_below_chars: usize,
    pub youtube_audio: bool,
}

impl Default for LinkerConfig {
    fn default() -> Self {
        Self {
            timeout_s: 15,
            max_bytes: 5_000_000,
            max_redirects: 5,
            per_domain_interval_s: 2.0,
            max_text_chars: 20_000,
            js_fallback_below_chars: 300,
            youtube_audio: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchConfig {
    /// Reciprocal Rank Fusion's constant.
    pub rrf_k: f64,
    pub max_results: usize,
    pub max_chars_per_result: usize,
    pub cache_seconds: u64,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            rrf_k: 60.0,
            max_results: 50,
            max_chars_per_result: 1500,
            cache_seconds: 60,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentConfig {
    pub max_rounds: u32,
    pub answer_timeout_s: u64,
    pub tool_output_token_budget: usize,
    /// Cosine similarity at which a cached answer is reused for the same scope.
    pub answer_cache_similarity: f32,
    pub answer_cache_hours: u32,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            max_rounds: 8,
            answer_timeout_s: 60,
            tool_output_token_budget: 6000,
            answer_cache_similarity: 0.92,
            answer_cache_hours: 24,
        }
    }
}

/// Who may reach the agent's MCP endpoint by name. The `Host` header is checked against
/// `allowed_hosts` (a DNS-rebinding guard); an empty list would switch the check off, so it
/// is refused at load. An entry without a port matches any port. `allowed_origins` stays
/// empty for clients that are not browsers; when set, a request carrying `Origin` must match.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct McpConfig {
    pub allowed_hosts: Vec<String>,
    pub allowed_origins: Vec<String>,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            allowed_hosts: ["localhost", "127.0.0.1", "::1", "agent"]
                .map(String::from)
                .to_vec(),
            allowed_origins: Vec::new(),
        }
    }
}

pub const MIN_VOLUME_BYTES: u64 = 1_000_000;
pub const MAX_VOLUME_BYTES: u64 = 4_000_000_000;

/// Backups of the database and of the logs (Q72 item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupConfig {
    /// No volume is larger. The ceiling is the owner's 4 GB, which also keeps a volume inside
    /// ZIP's own 32-bit limits; the floor lets a test force several volumes.
    pub max_volume_bytes: u64,
    /// Database backups kept, the newest first.
    pub keep: usize,
    /// Log archives kept; 0 keeps all of them.
    pub keep_logs: usize,
}

impl Default for BackupConfig {
    fn default() -> Self {
        Self {
            max_volume_bytes: MAX_VOLUME_BYTES,
            keep: 14,
            keep_logs: 0,
        }
    }
}

impl BackupConfig {
    fn validate(&self) -> Result<()> {
        if !(MIN_VOLUME_BYTES..=MAX_VOLUME_BYTES).contains(&self.max_volume_bytes) {
            return Err(CommonError::Config(format!(
                "backup.max_volume_bytes must be between {MIN_VOLUME_BYTES} and {MAX_VOLUME_BYTES}"
            )));
        }
        if self.keep == 0 {
            return Err(CommonError::Config(
                "backup.keep must be at least 1".to_string(),
            ));
        }
        Ok(())
    }
}

/// A change to one of the built-in jobs (spec §6.14): its time or whether it runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduleOverride {
    pub name: String,
    pub cron: Option<String>,
    pub enabled: Option<bool>,
}

#[cfg(test)]
mod tests;
