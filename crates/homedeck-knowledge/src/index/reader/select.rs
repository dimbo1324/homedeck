//! Which chat or topic a name stands for.

use homedeck_chats::selector::KnownChat;

use super::types::ChatChoice;
use crate::index::TopicInfo;

impl ChatChoice {
    pub(crate) fn known(&self) -> KnownChat {
        KnownChat {
            chat_id: self.chat_id,
            folder: self.folder.clone(),
            title: self.title.clone(),
            username: self.username.clone(),
        }
    }
}

/// A chat by its id, `@username`, `t.me` link, title or folder name.
pub(crate) fn select_chat(
    chats: &[ChatChoice],
    selector: &str,
) -> std::result::Result<i64, String> {
    let found: Vec<i64> = chats
        .iter()
        .filter(|chat| chat.known().answers_to(selector))
        .map(|chat| chat.chat_id)
        .collect();
    match found[..] {
        [chat_id] => Ok(chat_id),
        [] => Err("no chat in the archive has this name".to_string()),
        _ => Err("several chats have this name; use the chat id".to_string()),
    }
}

/// Whether the chat is the one `selector` names: its id, `@username`, link, title or folder.
pub fn chat_matches(chat: &ChatChoice, selector: &str) -> bool {
    chat.known().answers_to(selector)
}

/// A topic of the index by its id, whatever the case.
pub(super) fn select_topic(
    topics: &[TopicInfo],
    name: &str,
) -> std::result::Result<String, String> {
    let name = name.trim();
    topics
        .iter()
        .find(|topic| topic.id.eq_ignore_ascii_case(name))
        .map(|topic| topic.id.clone())
        .ok_or_else(|| {
            if topics.is_empty() {
                "there are no topics yet; write them in topics.toml".to_string()
            } else {
                let known: Vec<&str> = topics.iter().map(|topic| topic.id.as_str()).collect();
                format!("no topic has this id; the topics are {}", known.join(", "))
            }
        })
}
