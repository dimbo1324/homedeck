use homedeck_ai::chat::{ChatProvider, Usage};
use homedeck_ai::profile::ProviderProfile;
use homedeck_ai::tools::{ToolBox, ToolOutput};
use serde::Serialize;

use crate::citations::Citation;
use crate::settings::AssistantSettings;
use crate::store::ConversationStore;
use crate::store::sent_log::SentLog;

/// What an answer is made of. The front end builds it per question: the provider for the active
/// profile, the toolbox over the archive in use, and the key read from the credential store.
pub struct Environment<'a> {
    pub provider: &'a dyn ChatProvider,
    pub toolbox: &'a dyn ToolBox,
    pub store: &'a ConversationStore,
    pub sent_log: &'a SentLog,
    pub settings: &'a AssistantSettings,
    pub profile: &'a ProviderProfile,
    /// `Config::ai_api_enabled`, the one switch of every network AI.
    pub enabled: bool,
    pub key: Option<&'a str>,
}

pub struct Question<'a> {
    pub conversation: Option<&'a str>,
    pub text: &'a str,
    /// A period fixed above the input box; the model cannot change it.
    pub pinned_period: Option<&'a str>,
    pub now_unix: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToolStep {
    pub name: String,
    pub arguments: serde_json::Value,
    pub summary: String,
    pub outcome: String,
    pub is_error: bool,
    pub hits: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Started { conversation_id: String },
    Delta(String),
    ToolStarted { name: String },
    ToolFinished(ToolStep),
    PeriodRequired,
    NoToolsMode,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Answer {
    pub conversation_id: String,
    pub turn_seq: Option<i64>,
    pub text: String,
    pub citations: Vec<Citation>,
    pub steps: Vec<ToolStep>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub period_required: bool,
    pub cancelled: bool,
    pub stopped: Option<String>,
    /// The provider refused tools; the front end may remember it for the profile.
    pub tools_unsupported: bool,
}

pub(crate) fn add(usage: Usage, input: &mut u64, output: &mut u64) {
    *input += usage.input_tokens.unwrap_or(0);
    *output += usage.output_tokens.unwrap_or(0);
}

pub(crate) fn describe(name: &str, arguments: &serde_json::Value) -> String {
    let mut parts = Vec::new();
    for key in ["query", "text", "period", "ref"] {
        if let Some(value) = arguments[key].as_str().filter(|value| !value.is_empty()) {
            let shown: String = value.chars().take(60).collect();
            parts.push(format!("{key}: {shown}"));
        }
    }
    if let Some(chats) = arguments["chats"]
        .as_array()
        .filter(|chats| !chats.is_empty())
    {
        parts.push(format!("chats: {}", chats.len()));
    }
    if parts.is_empty() {
        name.to_string()
    } else {
        format!("{name} · {}", parts.join(" · "))
    }
}

/// A step of an answer as the stored turns show it again later.
pub fn replay_step(
    name: &str,
    arguments: &serde_json::Value,
    content: &str,
    is_error: bool,
) -> ToolStep {
    ToolStep {
        name: name.to_string(),
        arguments: arguments.clone(),
        summary: describe(name, arguments),
        outcome: first_facts(content),
        is_error,
        hits: content.matches("\n[c:").count() + usize::from(content.starts_with("[c:")),
    }
}

pub(crate) fn outcome_of(output: &ToolOutput) -> String {
    first_facts(&output.text)
}

fn first_facts(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| line.starts_with("total:") || line.starts_with("chats:"))
        .or_else(|| text.lines().next())
        .unwrap_or("");
    line.chars().take(120).collect()
}
