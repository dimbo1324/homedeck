//! Payloads of the assistant's commands and events (Q69, stage T3). An answer carries text a
//! model wrote and, through its steps, what tools found: the interface shows both as plain text.
//! Keys never appear here, in either direction of any outbound payload.

use homedeck_ai::profile::ProviderProfile;
use homedeck_assistant::{Answer, ToolStep};
use serde::Serialize;

/// A profile with what the screen needs to know about its key and its destination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssistantProfileView {
    #[serde(flatten)]
    pub profile: ProviderProfile,
    /// Whether a key is stored. The key itself never leaves the credential store.
    pub key_stored: bool,
    /// The data would leave this computer.
    pub cloud: bool,
    /// Where a request would go; `None` for the demo.
    pub host: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssistantStatus {
    /// `Config::ai_api_enabled`, the one switch of every network AI.
    pub enabled: bool,
    pub active_profile: String,
    pub profiles: Vec<AssistantProfileView>,
    /// An answer is being made now.
    pub busy: bool,
}

/// What `assistant:event` carries while an answer is made.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AssistantEventKind {
    Started { conversation_id: String },
    Delta { text: String },
    ToolStarted { name: String },
    Tool { step: ToolStep },
    PeriodRequired,
    NoTools,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssistantEventPayload {
    pub run_id: String,
    #[serde(flatten)]
    pub event: AssistantEventKind,
}

/// The one `assistant:finished` of a run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssistantFinishedEvent {
    pub run_id: String,
    pub ok: bool,
    pub cancelled: bool,
    pub error: Option<String>,
    pub error_code: Option<&'static str>,
    pub answer: Option<Answer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AssistantTurnRole {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssistantCitationView {
    pub chat_id: i64,
    pub msg_id: i64,
    pub verified: bool,
}

/// One message of a conversation as the screen draws it: a question, or an answer with the
/// steps that led to it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssistantTurnView {
    pub seq: i64,
    pub role: AssistantTurnRole,
    pub text: String,
    pub cancelled: bool,
    pub steps: Vec<ToolStep>,
    pub citations: Vec<AssistantCitationView>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    /// A search of this answer was refused for lack of a period.
    pub period_required: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AssistantConversationView {
    pub id: String,
    pub title: String,
    pub profile_id: String,
    pub model: String,
    pub turns: Vec<AssistantTurnView>,
}

/// A pseudonym of a conversation with the sender's name the archive holds. Shown on this
/// screen only; a provider never received the name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssistantPseudonym {
    /// `u1`, `u2`, …
    pub alias: String,
    pub name: String,
}
