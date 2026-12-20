#[derive(Debug, thiserror::Error)]
pub(crate) enum CliError {
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("{code}: {message}")]
    Api { code: String, message: String },
    #[error("could not reach {target}: {reason}")]
    Transport { target: String, reason: String },
    #[error("{0}")]
    Usage(String),
    #[error("{0}")]
    Other(String),
}

impl CliError {
    pub(crate) fn exit_code(&self) -> u8 {
        match self {
            Self::Unauthorized(_) => 3,
            Self::Usage(_) => 2,
            Self::Api { .. } | Self::Transport { .. } | Self::Other(_) => 1,
        }
    }

    pub(crate) fn usage(message: impl Into<String>) -> Self {
        Self::Usage(message.into())
    }

    pub(crate) fn other(message: impl std::fmt::Display) -> Self {
        Self::Other(message.to_string())
    }
}

#[cfg(test)]
mod tests;
