//! The chats the archive holds, for recognising a `t.me` link to one of them (spec F-LN-1).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, PoisonError, RwLock};

use knowledge_core::urls::TmeMessage;
use sqlx::PgPool;

use crate::error::Result;

#[derive(Debug, Default)]
pub(crate) struct ChatDirectory {
    by_username: HashMap<String, i64>,
    ids: HashSet<i64>,
}

impl ChatDirectory {
    pub(crate) fn new(chats: impl IntoIterator<Item = (i64, Option<String>)>) -> Self {
        let mut directory = Self::default();
        for (chat_id, username) in chats {
            directory.ids.insert(chat_id);
            if let Some(username) = username.filter(|name| !name.is_empty()) {
                directory.by_username.insert(
                    username.trim_start_matches('@').to_ascii_lowercase(),
                    chat_id,
                );
            }
        }
        directory
    }

    /// The `(chat, message)` a link points to, when its chat is in the archive.
    pub(crate) fn resolve(&self, link: &TmeMessage) -> Option<(i64, i64)> {
        match link {
            TmeMessage::Public { username, msg_id } => self
                .by_username
                .get(username)
                .map(|chat_id| (*chat_id, *msg_id)),
            TmeMessage::Private { channel, msg_id } => {
                let chat_id = TmeMessage::private_chat_id(*channel)?;
                self.ids.contains(&chat_id).then_some((chat_id, *msg_id))
            }
        }
    }
}

/// The directory shared by the indexer's tasks; a batch takes a snapshot of it.
#[derive(Default)]
pub(crate) struct SharedDirectory {
    current: RwLock<Arc<ChatDirectory>>,
}

impl SharedDirectory {
    pub(crate) fn snapshot(&self) -> Arc<ChatDirectory> {
        Arc::clone(&self.current.read().unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) async fn refresh(&self, pool: &PgPool) -> Result<()> {
        let rows: Vec<(i64, Option<String>)> =
            sqlx::query_as("SELECT chat_id, username FROM chats")
                .fetch_all(pool)
                .await?;
        *self.current.write().unwrap_or_else(PoisonError::into_inner) =
            Arc::new(ChatDirectory::new(rows));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
