use std::path::PathBuf;

use homedeck_ai::AiError;

pub type Result<T, E = AssistantError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AssistantError {
    #[error("sending to a model is switched off in the settings")]
    Disabled,

    #[error("no provider is set up")]
    NoProfile,

    #[error("there is no key stored for the profile {profile:?}")]
    NoKey { profile: String },

    #[error("the profile {profile:?} is not valid: {reason}")]
    BadProfile { profile: String, reason: String },

    #[error("the conversation is too long; start a new one")]
    ConversationTooLong,

    #[error("the answer took longer than {seconds} s")]
    TimedOut { seconds: u64 },

    #[error("there is no conversation {0:?}")]
    NoConversation(String),

    #[error("{0}")]
    Invalid(String),

    #[error(transparent)]
    Provider(#[from] AiError),

    #[error("the conversation store failed: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("cannot {action} {}: {source}", path.display())]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("{} is not valid JSON: {source}", path.display())]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

impl AssistantError {
    /// `create_dir_all`, with the folder named in the error.
    pub(crate) fn create_dir(folder: &std::path::Path) -> Result<()> {
        std::fs::create_dir_all(folder).map_err(|error| Self::io("create", folder, error))
    }

    pub(crate) fn io(action: &'static str, path: &std::path::Path, source: std::io::Error) -> Self {
        Self::Io {
            action,
            path: path.to_path_buf(),
            source,
        }
    }
}
