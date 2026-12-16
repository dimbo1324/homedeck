//! `<settings_dir>/assistant.json`: the profiles, the active one and the assistant's limits.
//! Keys are not here: they live in the OS credential store.

use std::fs;
use std::path::{Path, PathBuf};

use homedeck_ai::profile::{DEMO_PROFILE_ID, ProviderProfile, presets};
use homedeck_ai::tools::{PeriodPolicy, PrivacyPolicy};
use serde::{Deserialize, Serialize};

use crate::error::{AssistantError, Result};

pub const FILE_NAME: &str = "assistant.json";
pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodSettings {
    pub policy: PeriodPolicy,
    pub default: String,
    pub week_start: String,
    pub time_zone: String,
}

impl Default for PeriodSettings {
    fn default() -> Self {
        Self {
            policy: PeriodPolicy::Ask,
            default: "7d".to_string(),
            week_start: "monday".to_string(),
            time_zone: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    pub max_rounds: u32,
    pub max_calls_per_round: u32,
    pub tool_output_tokens: u64,
    pub context_share: f64,
    pub answer_timeout_seconds: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_rounds: 8,
            max_calls_per_round: 6,
            tool_output_tokens: 3000,
            context_share: 0.6,
            answer_timeout_seconds: 300,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentLogSettings {
    pub enabled: bool,
    pub retention_days: u32,
    pub max_megabytes: u64,
}

impl Default for SentLogSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            retention_days: 30,
            max_megabytes: 200,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssistantSettings {
    pub schema: u32,
    pub active_profile: String,
    pub profiles: Vec<ProviderProfile>,
    #[serde(default)]
    pub period: PeriodSettings,
    #[serde(default)]
    pub privacy: PrivacyPolicy,
    #[serde(default)]
    pub limits: Limits,
    #[serde(default)]
    pub sent_log: SentLogSettings,
}

impl Default for AssistantSettings {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            active_profile: DEMO_PROFILE_ID.to_string(),
            profiles: presets(),
            period: PeriodSettings::default(),
            privacy: PrivacyPolicy::default(),
            limits: Limits::default(),
            sent_log: SentLogSettings::default(),
        }
    }
}

pub fn path(settings_dir: &Path) -> PathBuf {
    settings_dir.join(FILE_NAME)
}

impl AssistantSettings {
    /// What the tools over the archive work with for one question: these settings' period,
    /// privacy and limits, the moment, and the pseudonyms the conversation already has.
    pub fn tool_context(
        &self,
        now_unix: i64,
        pinned_period: Option<String>,
        aliases: homedeck_ai::tools::Aliases,
    ) -> homedeck_ai::tools::ToolContext {
        homedeck_ai::tools::ToolContext {
            now_unix,
            time_zone: self.period.time_zone.clone(),
            period_policy: self.period.policy,
            default_period: self.period.default.clone(),
            pinned_period,
            privacy: self.privacy,
            aliases,
            output_tokens: self.limits.tool_output_tokens,
        }
    }

    pub fn profile(&self, id: &str) -> Option<&ProviderProfile> {
        self.profiles.iter().find(|profile| profile.id == id)
    }

    pub fn active(&self) -> Option<&ProviderProfile> {
        self.profile(&self.active_profile)
    }

    /// Replaces the profile with the same id, or adds it.
    pub fn upsert(&mut self, profile: ProviderProfile) {
        match self
            .profiles
            .iter_mut()
            .find(|known| known.id == profile.id)
        {
            Some(known) => *known = profile,
            None => self.profiles.push(profile),
        }
    }

    /// The demo profile can be edited but never lost, and nothing may be out of range.
    pub fn check(&self) -> Result<()> {
        for profile in &self.profiles {
            profile
                .validate()
                .map_err(|error| AssistantError::BadProfile {
                    profile: profile.id.clone(),
                    reason: error.to_string(),
                })?;
        }
        let mut ids: Vec<&str> = self.profiles.iter().map(|p| p.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() != self.profiles.len() {
            return Err(AssistantError::Invalid(
                "two profiles share an id".to_string(),
            ));
        }
        let limits = &self.limits;
        if !(1..=20).contains(&limits.max_rounds)
            || !(1..=20).contains(&limits.max_calls_per_round)
            || !(200..=50_000).contains(&limits.tool_output_tokens)
            || !(0.1..=0.95).contains(&limits.context_share)
            || !(10..=3600).contains(&limits.answer_timeout_seconds)
        {
            return Err(AssistantError::Invalid(
                "a limit is out of range".to_string(),
            ));
        }
        let privacy = &self.privacy;
        if !(50..=5000).contains(&privacy.max_snippet_chars)
            || !(1..=50).contains(&privacy.max_results_per_call)
        {
            return Err(AssistantError::Invalid(
                "a privacy setting is out of range".to_string(),
            ));
        }
        Ok(())
    }
}

/// The settings on disk, or the defaults when there is no file. A file that cannot be read is
/// an error: replacing it silently would drop the user's profiles.
pub fn load(settings_dir: &Path) -> Result<AssistantSettings> {
    let file = path(settings_dir);
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(AssistantSettings::default());
        }
        Err(error) => return Err(AssistantError::io("read", &file, error)),
    };
    let mut settings: AssistantSettings =
        serde_json::from_slice(&bytes).map_err(|source| AssistantError::Json {
            path: file.clone(),
            source,
        })?;
    if settings.profile(DEMO_PROFILE_ID).is_none()
        && let Some(demo) = demo_preset()
    {
        settings.profiles.insert(0, demo);
    }
    Ok(settings)
}

fn demo_preset() -> Option<ProviderProfile> {
    presets()
        .into_iter()
        .find(|profile| profile.id == DEMO_PROFILE_ID)
}

pub fn save(settings_dir: &Path, settings: &AssistantSettings) -> Result<()> {
    settings.check()?;
    fs::create_dir_all(settings_dir)
        .map_err(|error| AssistantError::io("create", settings_dir, error))?;
    let file = path(settings_dir);
    let temp = file.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(settings).map_err(|source| AssistantError::Json {
        path: file.clone(),
        source,
    })?;
    fs::write(&temp, bytes).map_err(|error| AssistantError::io("write", &temp, error))?;
    fs::rename(&temp, &file).map_err(|error| AssistantError::io("replace", &file, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_valid_and_start_on_the_demo() {
        let settings = AssistantSettings::default();
        settings.check().unwrap();
        assert_eq!(settings.active().unwrap().id, DEMO_PROFILE_ID);
    }

    #[test]
    fn settings_round_trip_and_a_missing_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).unwrap(), AssistantSettings::default());
        let mut settings = AssistantSettings {
            active_profile: "claude".to_string(),
            ..AssistantSettings::default()
        };
        settings.limits.max_rounds = 3;
        save(dir.path(), &settings).unwrap();
        assert_eq!(load(dir.path()).unwrap(), settings);
        assert!(!dir.path().join("assistant.json.tmp").exists());
    }

    #[test]
    fn a_broken_file_is_an_error_and_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(path(dir.path()), "{ not json").unwrap();
        assert!(matches!(load(dir.path()), Err(AssistantError::Json { .. })));
        assert_eq!(fs::read_to_string(path(dir.path())).unwrap(), "{ not json");
    }

    #[test]
    fn out_of_range_values_and_remote_http_are_refused_on_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = AssistantSettings::default();
        settings.limits.context_share = 2.0;
        assert!(save(dir.path(), &settings).is_err());
        let mut settings = AssistantSettings::default();
        settings.upsert(ProviderProfile {
            base_url: "http://api.example.org/v1".to_string(),
            ..settings.profile("groq").unwrap().clone()
        });
        assert!(matches!(
            save(dir.path(), &settings),
            Err(AssistantError::BadProfile { .. })
        ));
        assert!(!path(dir.path()).exists());
    }

    #[test]
    fn the_demo_profile_comes_back_when_a_file_lacks_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = AssistantSettings::default();
        settings
            .profiles
            .retain(|profile| profile.id != DEMO_PROFILE_ID);
        settings.active_profile = "claude".to_string();
        fs::write(path(dir.path()), serde_json::to_vec(&settings).unwrap()).unwrap();
        assert!(load(dir.path()).unwrap().profile(DEMO_PROFILE_ID).is_some());
    }
}
