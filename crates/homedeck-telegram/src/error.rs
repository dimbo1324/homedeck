//! The two error families of the crate. Neither ever carries a message, a name, a phone
//! number or an invite hash: a text here may end up in a log.

use std::path::PathBuf;

use homedeck_chats::ChatsError;

/// What a call to Telegram can end in. Expected states (a flood wait, a lost chat, a revoked
/// session) are values here, not panics.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GatewayError {
    #[error("telegram asked to wait {0} s")]
    FloodWait(u32),
    #[error("telegram limits the whole account (PEER_FLOOD)")]
    PeerFlood,
    #[error("access to the chat was lost")]
    AccessLost,
    #[error("the session was revoked")]
    SessionRevoked,
    #[error("connection failure")]
    Network,
    #[error("the request timed out")]
    Timeout,
    #[error("the chat is not in the session's peer cache")]
    UnknownPeer,
    #[error("the client library failed")]
    Library,
    #[error("telegram error {code} {name}")]
    Rpc { code: i32, name: String },
    #[error("unexpected response: {0}")]
    Unexpected(&'static str),
    #[error("the login code is wrong")]
    WrongCode,
    #[error("the login code has expired")]
    CodeExpired,
    #[error("the password is wrong")]
    WrongPassword,
    #[error("the phone number was refused")]
    BadPhone,
    #[error("no login is in progress")]
    NoLoginInProgress,
}

impl GatewayError {
    /// A short stable word for status and logs.
    pub fn code(&self) -> &'static str {
        match self {
            Self::FloodWait(_) => "flood_wait",
            Self::PeerFlood => "peer_flood",
            Self::AccessLost => "access_lost",
            Self::SessionRevoked => "session_revoked",
            Self::Network => "network",
            Self::Timeout => "timeout",
            Self::UnknownPeer => "unknown_peer",
            Self::Library => "library",
            Self::Rpc { .. } => "rpc",
            Self::Unexpected(_) => "unexpected",
            Self::WrongCode => "wrong_code",
            Self::CodeExpired => "code_expired",
            Self::WrongPassword => "wrong_password",
            Self::BadPhone => "bad_phone",
            Self::NoLoginInProgress => "no_login",
        }
    }
}

pub type Result<T, E = TelegramError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum TelegramError {
    #[error("collection is switched off in the settings")]
    Disabled,
    #[error("api_id is not set")]
    NotConfigured,
    #[error("the settings are invalid: {0}")]
    InvalidSettings(String),
    #[error("{} is damaged; fix or delete it before saving settings", path.display())]
    SettingsDamaged { path: PathBuf },
    #[error("cannot {action} {}: {source}", path.display())]
    Io {
        action: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the archive is in use by another process")]
    ArchiveBusy,
    #[error("ChatImport is running; close it before collecting")]
    ChatImportRunning,
    #[error("the archive failed ({kind})")]
    Archive {
        kind: &'static str,
        #[source]
        source: ChatsError,
    },
    #[error("the session store failed: {0}")]
    Session(#[from] crate::session::SessionStoreError),
    #[error("the OS credential store refused the operation: {message}")]
    CredentialStore { message: String },
    #[error(transparent)]
    Gateway(#[from] GatewayError),
    #[error("the service is not running")]
    NotRunning,
    #[error("the service did not answer in time")]
    Timeout,
    #[error("the service thread could not start")]
    Thread,
    #[error("the command is not valid here: {0}")]
    BadCommand(&'static str),
}

impl From<ChatsError> for TelegramError {
    fn from(source: ChatsError) -> Self {
        match source {
            ChatsError::Locked { .. } => Self::ArchiveBusy,
            other => Self::Archive {
                kind: chats_kind(&other),
                source: other,
            },
        }
    }
}

pub(crate) fn chats_kind(error: &ChatsError) -> &'static str {
    match error {
        ChatsError::Io { .. } => "io",
        ChatsError::StateUnreadable { .. } => "state_unreadable",
        ChatsError::PartMissing { .. } => "part_missing",
        ChatsError::StateGone { .. } => "state_gone",
        ChatsError::Locked { .. } => "locked",
        ChatsError::RewritePending { .. } => "rewrite_pending",
        _ => "other",
    }
}

impl TelegramError {
    pub(crate) fn io(action: &'static str, path: &std::path::Path, source: std::io::Error) -> Self {
        Self::Io {
            action,
            path: path.to_path_buf(),
            source,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::NotConfigured => "not_configured",
            Self::InvalidSettings(_) => "invalid_settings",
            Self::SettingsDamaged { .. } => "settings_damaged",
            Self::Io { .. } => "io",
            Self::ArchiveBusy => "archive_busy",
            Self::ChatImportRunning => "chatimport_running",
            Self::Archive { .. } => "archive",
            Self::Session(_) => "session",
            Self::CredentialStore { .. } => "credential_store",
            Self::Gateway(error) => error.code(),
            Self::NotRunning => "not_running",
            Self::Timeout => "timeout",
            Self::Thread => "thread",
            Self::BadCommand(_) => "bad_command",
        }
    }
}
