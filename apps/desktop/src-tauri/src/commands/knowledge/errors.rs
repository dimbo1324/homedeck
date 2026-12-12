//! How the archive's and the index's failures reach the webview. Messages are the crates'
//! own and never quote a message of a chat.

use homedeck_chats::ChatsError;
use homedeck_knowledge::KnowledgeError;

use crate::error::{CommandError, code};

impl From<ChatsError> for CommandError {
    fn from(error: ChatsError) -> Self {
        let coded = match &error {
            ChatsError::Locked { .. } => Some(code::ARCHIVE_LOCKED),
            ChatsError::SettingsUnreadable { .. } => Some(code::TELEGRAM_SETTINGS_UNREADABLE),
            ChatsError::Io { source, .. } => crate::error::io_code(source),
            _ => None,
        };
        Self::new(error).with_code(coded)
    }
}

impl From<KnowledgeError> for CommandError {
    fn from(error: KnowledgeError) -> Self {
        match error {
            KnowledgeError::Query(problem) => Self::coded(code::QUERY_INVALID, problem),
            KnowledgeError::Archive(archive) => Self::from(archive),
            KnowledgeError::Io { source, .. } => {
                Self::new(&source).with_code(crate::error::io_code(&source))
            }
            other => Self::coded(code::INDEX_UNAVAILABLE, other),
        }
    }
}
