//! Provider profiles: where a chat goes, as plain data. The transport that acts on a profile
//! lives in `homedeck-ai-api`; the assistant only stores and shows them.

use serde::{Deserialize, Serialize};

pub const DEMO_PROFILE_ID: &str = "demo";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    #[serde(rename = "openai_compatible")]
    OpenAiCompatible,
    Anthropic,
    /// Answers from the tools alone, on this computer: no key, no network.
    Demo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolSupport {
    #[default]
    Auto,
    Yes,
    No,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaxTokensField {
    #[default]
    MaxTokens,
    MaxCompletionTokens,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderProfile {
    pub id: String,
    pub kind: ProviderKind,
    pub display_name: String,
    pub base_url: String,
    /// As the provider spells it; free-form, because new models appear faster than releases.
    pub model: String,
    pub key_required: bool,
    #[serde(default)]
    pub supports_tools: ToolSupport,
    pub context_tokens: u64,
    pub max_output_tokens: u32,
    #[serde(default)]
    pub max_tokens_field: MaxTokensField,
    #[serde(default)]
    pub extra_headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    #[error("a profile needs an id of letters, digits, '-' and '_' (up to 40 characters)")]
    BadId,
    #[error("the address is not a valid http(s) URL")]
    BadUrl,
    #[error("only a local server may be reached over http; use https for this address")]
    InsecureRemote,
}

impl ProviderProfile {
    /// The host is this computer. Only such a profile may use `http://`.
    pub fn is_local(&self) -> bool {
        host_of(&self.base_url).is_some_and(|host| is_loopback(&host))
    }

    pub fn is_cloud(&self) -> bool {
        self.kind != ProviderKind::Demo && !self.is_local()
    }

    pub fn host(&self) -> Option<String> {
        host_of(&self.base_url)
    }

    pub fn validate(&self) -> Result<(), ProfileError> {
        let id_ok = !self.id.is_empty()
            && self.id.chars().count() <= 40
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !id_ok {
            return Err(ProfileError::BadId);
        }
        if self.kind == ProviderKind::Demo {
            return Ok(());
        }
        let lower = self.base_url.to_ascii_lowercase();
        let is_http = lower.starts_with("http://");
        if !is_http && !lower.starts_with("https://") {
            return Err(ProfileError::BadUrl);
        }
        let host = host_of(&self.base_url).ok_or(ProfileError::BadUrl)?;
        if is_http && !is_loopback(&host) {
            return Err(ProfileError::InsecureRemote);
        }
        Ok(())
    }
}

fn is_loopback(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

/// The host of an http(s) URL, lower case, without port, credentials or brackets.
fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    let host = if let Some(inner) = authority.strip_prefix('[') {
        inner.split(']').next()?
    } else {
        authority.split(':').next()?
    };
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

fn preset(id: &str, kind: ProviderKind, name: &str, url: &str, model: &str) -> ProviderProfile {
    let mut profile = ProviderProfile {
        id: id.to_string(),
        kind,
        display_name: name.to_string(),
        base_url: url.to_string(),
        model: model.to_string(),
        key_required: false,
        supports_tools: if kind == ProviderKind::Anthropic {
            ToolSupport::Yes
        } else {
            ToolSupport::Auto
        },
        context_tokens: 128_000,
        max_output_tokens: 4000,
        max_tokens_field: MaxTokensField::MaxTokens,
        extra_headers: Vec::new(),
    };
    if profile.is_local() || kind == ProviderKind::Demo {
        profile.context_tokens = 32_000;
        profile.max_output_tokens = 2000;
    } else {
        profile.key_required = true;
    }
    profile
}

/// The built-in starting values. Addresses and limits change faster than releases, so a user
/// edits them, and the model is picked from the provider's own list.
pub fn presets() -> Vec<ProviderProfile> {
    use ProviderKind::{Anthropic, Demo, OpenAiCompatible as Compat};
    let mut openai = preset("openai", Compat, "OpenAI", "https://api.openai.com/v1", "");
    openai.max_tokens_field = MaxTokensField::MaxCompletionTokens;
    let mut claude = preset(
        "claude",
        Anthropic,
        "Anthropic Claude",
        "https://api.anthropic.com",
        "claude-sonnet-5-5",
    );
    claude.context_tokens = 1_000_000;
    claude.max_output_tokens = 8000;
    vec![
        preset("demo", Demo, "Demo (no key, no network)", "", "demo"),
        preset(
            "nvidia",
            Compat,
            "NVIDIA API Catalog",
            "https://integrate.api.nvidia.com/v1",
            "",
        ),
        preset(
            "openrouter",
            Compat,
            "OpenRouter",
            "https://openrouter.ai/api/v1",
            "",
        ),
        preset(
            "opencode-zen",
            Compat,
            "OpenCode Zen",
            "https://opencode.ai/zen/v1",
            "",
        ),
        preset("groq", Compat, "Groq", "https://api.groq.com/openai/v1", ""),
        openai,
        preset(
            "ollama",
            Compat,
            "Ollama (local)",
            "http://localhost:11434/v1",
            "",
        ),
        preset(
            "lm-studio",
            Compat,
            "LM Studio (local)",
            "http://localhost:1234/v1",
            "",
        ),
        claude,
    ]
}

/// The models the Anthropic preset offers before the provider's own list is read.
pub const ANTHROPIC_MODELS: &[&str] = &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_is_valid_and_its_id_is_unique() {
        let all = presets();
        for profile in &all {
            profile
                .validate()
                .unwrap_or_else(|e| panic!("{}: {e}", profile.id));
        }
        let mut ids: Vec<_> = all.iter().map(|p| p.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
    }

    #[test]
    fn only_loopback_hosts_are_local() {
        let mut profile = presets().into_iter().find(|p| p.id == "ollama").unwrap();
        assert!(profile.is_local() && !profile.is_cloud());
        for url in [
            "https://localhost.evil.com/v1",
            "http://127.0.0.1.evil.com/v1",
            "http://user@evil.com:80/v1",
            "https://api.openai.com/v1",
        ] {
            profile.base_url = url.to_string();
            assert!(!profile.is_local(), "{url}");
        }
        profile.base_url = "http://[::1]:8080/v1".to_string();
        assert!(profile.is_local());
        profile.base_url = "http://user:pw@localhost:11434/v1".to_string();
        assert!(profile.is_local());
    }

    #[test]
    fn http_is_refused_for_a_remote_host() {
        let mut profile = presets().into_iter().find(|p| p.id == "groq").unwrap();
        profile.base_url = "http://api.groq.com/openai/v1".to_string();
        assert_eq!(profile.validate(), Err(ProfileError::InsecureRemote));
        profile.base_url = "ftp://api.groq.com".to_string();
        assert_eq!(profile.validate(), Err(ProfileError::BadUrl));
    }

    #[test]
    fn a_bad_id_is_refused() {
        let mut profile = presets().remove(1);
        for id in ["", "a b", "x/y", &"a".repeat(41)] {
            profile.id = id.to_string();
            assert_eq!(profile.validate(), Err(ProfileError::BadId), "{id}");
        }
    }

    #[test]
    fn the_default_claude_models_are_the_documented_ones() {
        let claude = presets().into_iter().find(|p| p.id == "claude").unwrap();
        assert!(ANTHROPIC_MODELS.contains(&claude.model.as_str()));
    }

    #[test]
    fn a_profile_is_written_and_read_in_the_documented_shape() {
        let text = r#"{ "id": "nvidia", "kind": "openai_compatible", "display_name": "NVIDIA",
            "base_url": "https://integrate.api.nvidia.com/v1", "model": "",
            "key_required": true, "supports_tools": "auto", "context_tokens": 128000,
            "max_output_tokens": 4000, "max_tokens_field": "max_tokens", "extra_headers": [] }"#;
        let profile: ProviderProfile = serde_json::from_str(text).unwrap();
        assert_eq!(profile.kind, ProviderKind::OpenAiCompatible);
        assert!(profile.is_cloud());
        let again = serde_json::to_value(&profile).unwrap();
        assert_eq!(again["kind"], "openai_compatible");
        assert_eq!(again["max_tokens_field"], "max_tokens");
        let claude = presets().into_iter().find(|p| p.id == "claude").unwrap();
        assert_eq!(serde_json::to_value(&claude).unwrap()["kind"], "anthropic");
    }
}
