//! How the assistant's failures reach the webview. The messages are the crates' own and name
//! a provider by id and a status by number; they never quote a request or a response.

use homedeck_ai::AiError;
use homedeck_assistant::AssistantError;

use crate::error::{CommandError, code, io_code};

pub fn ai_code(error: &AiError) -> Option<&'static str> {
    match error {
        AiError::NoKey { .. } => Some(code::NO_STORED_KEY),
        AiError::Status {
            status: 401 | 403, ..
        } => Some(code::ASSISTANT_KEY_REJECTED),
        AiError::ModelNotFound { .. } => Some(code::ASSISTANT_MODEL_NOT_FOUND),
        AiError::RateLimited { .. } => Some(code::ASSISTANT_RATE_LIMITED),
        AiError::ContextTooLong { .. } => Some(code::ASSISTANT_TOO_LONG),
        AiError::Transport { .. } => Some(code::ASSISTANT_UNREACHABLE),
        AiError::BadEndpoint { .. } => Some(code::ASSISTANT_BAD_PROFILE),
        AiError::Cancelled => Some(code::CANCELLED),
        AiError::UnknownProvider { .. } => Some(code::UNKNOWN_PROVIDER),
        _ => None,
    }
}

impl From<AssistantError> for CommandError {
    fn from(error: AssistantError) -> Self {
        let coded = match &error {
            AssistantError::Disabled => Some(code::AI_DISABLED),
            AssistantError::NoKey { .. } => Some(code::NO_STORED_KEY),
            AssistantError::NoProfile => Some(code::ASSISTANT_NO_PROFILE),
            AssistantError::BadProfile { .. } => Some(code::ASSISTANT_BAD_PROFILE),
            AssistantError::ConversationTooLong => Some(code::ASSISTANT_TOO_LONG),
            AssistantError::TimedOut { .. } => Some(code::ASSISTANT_TIMEOUT),
            AssistantError::NoConversation(_) => Some(code::ASSISTANT_NO_CONVERSATION),
            AssistantError::Invalid(_) => Some(code::ASSISTANT_INVALID),
            AssistantError::Provider(provider) => ai_code(provider),
            AssistantError::Io { source, .. } => io_code(source),
            _ => None,
        };
        Self::new(error).with_code(coded)
    }
}
