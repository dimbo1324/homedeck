//! Why a phase of a worker ended early. Everything that is not a plain `Ok` is one of these.

use homedeck_chats::ChatsError;

use crate::error::GatewayError;

#[derive(Debug)]
pub(crate) enum Halt {
    Stop,
    /// The folder was deleted on purpose: start again from the head.
    Refetch,
    Gateway(GatewayError),
    /// `state.json` is gone or unreadable: the folder may have been removed or moved.
    State(ChatsError),
    Archive(ChatsError),
    Lost(&'static str),
}

impl From<GatewayError> for Halt {
    fn from(error: GatewayError) -> Self {
        Self::Gateway(error)
    }
}

impl From<ChatsError> for Halt {
    fn from(error: ChatsError) -> Self {
        match error {
            ChatsError::StateGone { .. } | ChatsError::StateUnreadable { .. } => Self::State(error),
            other => Self::Archive(other),
        }
    }
}

impl Halt {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Stop => "stopped",
            Self::Refetch => "refetch",
            Self::Gateway(error) => error.code(),
            Self::State(error) => crate::error::chats_kind(error),
            Self::Archive(error) => crate::error::chats_kind(error),
            Self::Lost(what) => what,
        }
    }
}

pub(crate) type HaltResult<T> = Result<T, Halt>;
