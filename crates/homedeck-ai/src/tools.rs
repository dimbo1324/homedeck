//! What the model may call, and what a call hands back.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// JSON Schema of the arguments.
    pub input_schema: serde_json::Value,
}

/// A message a tool returned, as the citation marker `[c:<chat_id>:<msg_id>]` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SourceRef {
    pub chat_id: i64,
    pub msg_id: i64,
}

/// The pattern of [`SourceRef::marker`], capturing the chat id and the message id: the
/// tools that write markers and the check that reads them back agree on it here.
pub const MARKER_PATTERN: &str = r"\[c:(-?\d+):(\d+)\]";

impl SourceRef {
    pub fn marker(&self) -> String {
        format!("[c:{}:{}]", self.chat_id, self.msg_id)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolOutput {
    /// What the model reads.
    pub text: String,
    /// What the interface shows.
    pub structured: Option<serde_json::Value>,
    pub is_error: bool,
    /// The messages this call returned. Only these may be cited later.
    pub citations: Vec<SourceRef>,
}

impl ToolOutput {
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            structured: None,
            is_error: true,
            citations: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeriodPolicy {
    /// A search without a period answers `period_required` and the model asks.
    #[default]
    Ask,
    /// A search without a period takes `default_period`, and says so.
    Default,
}

/// What may leave the computer inside a tool's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivacyPolicy {
    pub mask_phones_and_emails: bool,
    pub max_snippet_chars: usize,
    pub max_results_per_call: u32,
}

impl Default for PrivacyPolicy {
    fn default() -> Self {
        Self {
            mask_phones_and_emails: true,
            max_snippet_chars: 600,
            max_results_per_call: 20,
        }
    }
}

/// Senders as `u1`, `u2`, ... in the order they first appeared in one conversation: a counter,
/// never a hash, so an alias says nothing about the person. The table stays on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Aliases {
    by_sender: BTreeMap<i64, u32>,
}

impl Aliases {
    pub fn from_pairs(pairs: impl IntoIterator<Item = (i64, u32)>) -> Self {
        Self {
            by_sender: pairs.into_iter().collect(),
        }
    }

    pub fn alias(&mut self, sender_id: i64) -> String {
        let next = u32::try_from(self.by_sender.len() + 1).unwrap_or(u32::MAX);
        let number = *self.by_sender.entry(sender_id).or_insert(next);
        format!("u{number}")
    }

    pub fn pairs(&self) -> impl Iterator<Item = (i64, u32)> + '_ {
        self.by_sender
            .iter()
            .map(|(sender, number)| (*sender, *number))
    }
}

/// Everything a tool needs from the conversation it runs in.
#[derive(Debug, Clone)]
pub struct ToolContext {
    pub now_unix: i64,
    /// A name from the time zone database; empty is this computer's zone.
    pub time_zone: String,
    pub period_policy: PeriodPolicy,
    pub default_period: String,
    /// A period the user fixed above the input box; the model cannot change it.
    pub pinned_period: Option<String>,
    pub privacy: PrivacyPolicy,
    pub aliases: Aliases,
    /// A tool's answer is cut to about this many tokens.
    pub output_tokens: u64,
}

/// Tools the model may call. Implemented over the archive by `homedeck-knowledge`.
pub trait ToolBox: Send + Sync {
    /// In a fixed order: the prompt cache depends on it.
    fn specs(&self) -> Vec<ToolSpec>;

    fn call(
        &self,
        name: &str,
        arguments: &serde_json::Value,
        context: &mut ToolContext,
    ) -> ToolOutput;

    /// A few lines on what is mounted, for the system prompt.
    fn sources_summary(&self) -> String;
}
