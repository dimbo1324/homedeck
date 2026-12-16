//! `<settings_dir>/telegram.json`. The same file carries keys that belong to other modules
//! (`archive_root`, `use_demo`): they are never modelled here, only carried through a save.
//! A file that does not parse reads as the defaults and is never overwritten.

use std::path::{Path, PathBuf};

use homedeck_chats::fileio::atomic_write;
use homedeck_core::AppPaths;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{Result, TelegramError};

pub const FILE_NAME: &str = "telegram.json";
pub const MEDIA_TYPES: [&str; 7] = [
    "photo",
    "voice",
    "video_note",
    "video",
    "audio",
    "document",
    "sticker",
];
pub const GIB: u64 = 1024 * 1024 * 1024;
pub const MIB: u64 = 1024 * 1024;

/// The longest pause a setting can ask for. `Duration::from_secs_f64` panics on a value it
/// cannot hold, and a hand-edited `1e300` must not take the collector down.
const MAX_PAUSE_SECONDS: f64 = 24.0 * 3600.0;

/// A pause given in seconds, kept between nothing and a day; a value that is not a number is
/// no pause (`clamp` would pass it through, and `from_secs_f64` would panic on it).
pub(crate) fn pause_of(seconds: f64) -> std::time::Duration {
    let seconds = if seconds.is_nan() { 0.0 } else { seconds };
    std::time::Duration::from_secs_f64(seconds.clamp(0.0, MAX_PAUSE_SECONDS))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TelegramGroup {
    pub api_id: i64,
    pub flood_sleep_threshold: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputGroup {
    pub include_sender_names: bool,
    pub max_chunk_mb: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryGroup {
    pub reload_check_seconds: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecheckGroup {
    pub enabled: bool,
    pub days: u32,
    pub daily_at: String,
    pub pause_between_chats_sec: f64,
    /// An IANA zone name; empty is the system's zone (D6).
    pub timezone: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LiveGroup {
    pub flush_every_messages: usize,
    pub flush_every_seconds: u64,
    pub reconcile_every_minutes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackfillGroup {
    pub batch_size: usize,
    pub pause_between_requests_sec: f64,
    pub pause_between_chats_sec: f64,
    pub max_parallel_chats: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiskGroup {
    pub low_watermark_gb: u64,
    pub high_watermark_gb: u64,
    pub check_every_minutes: u64,
    pub protect_recent_days: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatchGroup {
    pub check_every_seconds: u64,
    pub confirm_checks: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaGroup {
    pub enabled: bool,
    pub types: Vec<String>,
    pub max_file_mb: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventsGroup {
    pub track_edits: bool,
    pub track_deletes: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CollectorGroup {
    pub enabled: bool,
}

macro_rules! defaults {
    ($type:ident { $($field:ident : $value:expr),* $(,)? }) => {
        impl Default for $type {
            fn default() -> Self {
                Self { $($field: $value),* }
            }
        }
    };
}

defaults!(TelegramGroup {
    api_id: 0,
    flood_sleep_threshold: 120
});
defaults!(OutputGroup {
    include_sender_names: true,
    max_chunk_mb: 20
});
defaults!(LibraryGroup {
    reload_check_seconds: 10
});
defaults!(RecheckGroup {
    enabled: true,
    days: 7,
    daily_at: "04:00".to_string(),
    pause_between_chats_sec: 10.0,
    timezone: String::new(),
});
defaults!(LiveGroup {
    flush_every_messages: 5,
    flush_every_seconds: 30,
    reconcile_every_minutes: 10
});
defaults!(BackfillGroup {
    batch_size: 100,
    pause_between_requests_sec: 1.0,
    pause_between_chats_sec: 5.0,
    max_parallel_chats: 1,
});
defaults!(DiskGroup {
    low_watermark_gb: 15,
    high_watermark_gb: 17,
    check_every_minutes: 5,
    protect_recent_days: 30,
});
defaults!(WatchGroup {
    check_every_seconds: 10,
    confirm_checks: 2
});
defaults!(MediaGroup {
    enabled: false,
    types: Vec::new(),
    max_file_mb: 50
});
defaults!(EventsGroup {
    track_edits: true,
    track_deletes: true
});
defaults!(CollectorGroup { enabled: false });

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TelegramSettings {
    pub telegram: TelegramGroup,
    pub output: OutputGroup,
    pub library: LibraryGroup,
    pub recheck: RecheckGroup,
    pub live: LiveGroup,
    pub backfill: BackfillGroup,
    pub disk: DiskGroup,
    pub watch: WatchGroup,
    pub media: MediaGroup,
    pub events: EventsGroup,
    pub collector: CollectorGroup,
}

impl TelegramSettings {
    pub fn validate(&self) -> Result<()> {
        let bad = |text: &str| Err(TelegramError::InvalidSettings(text.to_string()));
        if self.output.max_chunk_mb < 1 {
            return bad("output.max_chunk_mb must be at least 1");
        }
        if self.library.reload_check_seconds < 1 {
            return bad("library.reload_check_seconds must be at least 1");
        }
        if self.recheck.days < 1 {
            return bad("recheck.days must be at least 1");
        }
        if crate::recheck::parse_daily_at(&self.recheck.daily_at).is_none() {
            return bad("recheck.daily_at must be HH:MM");
        }
        if crate::recheck::zone_of(&self.recheck.timezone).is_none() {
            return bad("recheck.timezone is not a known time zone");
        }
        if self.recheck.pause_between_chats_sec < 0.0 {
            return bad("recheck.pause_between_chats_sec must not be negative");
        }
        let live = &self.live;
        if live.flush_every_messages < 1
            || live.flush_every_seconds < 1
            || live.reconcile_every_minutes < 1
        {
            return bad("live.* must be at least 1");
        }
        let backfill = &self.backfill;
        if backfill.batch_size < 1 || backfill.max_parallel_chats < 1 {
            return bad("backfill.batch_size and max_parallel_chats must be at least 1");
        }
        if backfill.pause_between_requests_sec < 0.0 || backfill.pause_between_chats_sec < 0.0 {
            return bad("backfill pauses must not be negative");
        }
        if self.disk.high_watermark_gb <= self.disk.low_watermark_gb {
            return bad("disk.high_watermark_gb must exceed low_watermark_gb");
        }
        if self.disk.check_every_minutes < 1
            || self.watch.check_every_seconds < 1
            || self.watch.confirm_checks < 1
        {
            return bad("disk.check_every_minutes and watch.* must be at least 1");
        }
        if let Some(kind) = self
            .media
            .types
            .iter()
            .find(|kind| !MEDIA_TYPES.contains(&kind.as_str()))
        {
            return Err(TelegramError::InvalidSettings(format!(
                "media.types: {kind:?} is not a media type"
            )));
        }
        Ok(())
    }

    pub fn max_chunk_bytes(&self) -> u64 {
        self.output.max_chunk_mb.saturating_mul(MIB)
    }
}

pub fn settings_file(paths: &AppPaths) -> PathBuf {
    paths.settings_dir().join(FILE_NAME)
}

fn read_object(path: &Path) -> std::result::Result<Option<Map<String, Value>>, ()> {
    let Ok(bytes) = std::fs::read(path) else {
        return if path.exists() { Err(()) } else { Ok(None) };
    };
    let text = String::from_utf8(bytes).map_err(|_| ())?;
    match serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) {
        Ok(Value::Object(map)) => Ok(Some(map)),
        _ => Err(()),
    }
}

/// The saved settings; a missing or damaged file gives the defaults and stays as it is.
pub fn load(paths: &AppPaths) -> TelegramSettings {
    read_object(&settings_file(paths))
        .ok()
        .flatten()
        .and_then(|map| serde_json::from_value(Value::Object(map)).ok())
        .unwrap_or_default()
}

/// Writes atomically, carrying every key this module does not model. A file that does not
/// parse is refused: replacing it would destroy whatever the other modules keep there.
pub fn save(paths: &AppPaths, settings: &TelegramSettings) -> Result<()> {
    settings.validate()?;
    let path = settings_file(paths);
    let mut merged = read_object(&path)
        .map_err(|()| TelegramError::SettingsDamaged { path: path.clone() })?
        .unwrap_or_default();
    let Ok(Value::Object(ours)) = serde_json::to_value(settings) else {
        return Err(TelegramError::InvalidSettings("not an object".to_string()));
    };
    for (key, value) in ours {
        match (merged.get_mut(&key), value) {
            (Some(Value::Object(existing)), Value::Object(fresh)) => existing.extend(fresh),
            (_, value) => {
                merged.insert(key, value);
            }
        }
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(merged))
        .map_err(|error| TelegramError::InvalidSettings(error.to_string()))?;
    text.push('\n');
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .map_err(|source| TelegramError::io("create", folder, source))?;
    }
    atomic_write(&path, text.as_bytes()).map_err(TelegramError::from)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::pause_of;

    #[test]
    fn a_pause_from_the_settings_never_panics_and_stays_within_a_day() {
        assert_eq!(pause_of(2.5), Duration::from_millis(2500));
        assert_eq!(pause_of(-3.0), Duration::ZERO);
        assert_eq!(pause_of(f64::NAN), Duration::ZERO);
        assert_eq!(pause_of(1e300), Duration::from_secs(24 * 3600));
        assert_eq!(pause_of(f64::INFINITY), Duration::from_secs(24 * 3600));
    }
}
