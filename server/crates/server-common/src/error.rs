use std::path::PathBuf;

pub type Result<T, E = CommonError> = std::result::Result<T, E>;

/// Errors of the shared layer. A message never carries a message text, a name, a token or a
/// secret's value: only what failed and where.
#[derive(Debug, thiserror::Error)]
pub enum CommonError {
    #[error("configuration: {0}")]
    Config(String),

    #[error("could not read {path}: {source}")]
    ReadFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("secret `{0}` is missing: neither /run/secrets/{0}, ${{{1}_FILE}} nor ${{{1}}} is set")]
    MissingSecret(String, String),

    #[error("environment variable {0} is not valid: {1}")]
    BadEnv(&'static str, String),

    #[error("bus: {0}")]
    Bus(String),

    #[error("bus request to {subject} failed: {reason}")]
    Request { subject: String, reason: String },

    #[error("event could not be encoded or decoded: {0}")]
    Codec(#[from] serde_json::Error),

    #[error("the GPU lock is held by {holder}")]
    GpuBusy { holder: String },

    #[error("model call refused: {0}")]
    Privacy(String),
    /// A `local_only` chat would need a local model, and this machine serves none: the work
    /// is left undone rather than sent to a cloud provider.
    #[error("a local_only chat needs a local model, and none runs here")]
    LocalModelUnavailable,

    #[error("model gateway: {0}")]
    Llm(String),

    /// The spending guard refused a paid call; the caller degrades or skips the step.
    #[error("{0}")]
    Spending(#[from] crate::spending::Refusal),

    #[error("health server: {0}")]
    Health(String),
}

impl CommonError {
    pub fn bus(error: impl std::fmt::Display) -> Self {
        Self::Bus(error.to_string())
    }
}
