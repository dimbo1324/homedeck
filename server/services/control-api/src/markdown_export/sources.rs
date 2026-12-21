use std::collections::BTreeSet;

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChatInfo {
    pub(super) chat_id: i64,
    pub(super) title: Option<String>,
    pub(super) username: Option<String>,
    pub(super) local_only: bool,
}

impl ChatInfo {
    pub(super) fn label(&self) -> String {
        self.title
            .clone()
            .filter(|title| !title.trim().is_empty())
            .or_else(|| self.username.clone())
            .unwrap_or_else(|| self.chat_id.to_string())
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Sources {
    pub(super) names: Vec<String>,
    pub(super) private: bool,
}

/// A chat the database does not know counts as private, as everywhere in the system.
pub(super) fn of_chat_ids(chat_ids: impl IntoIterator<Item = i64>, chats: &[ChatInfo]) -> Sources {
    let wanted: BTreeSet<i64> = chat_ids.into_iter().collect();
    let mut sources = collect(chats.iter().filter(|chat| wanted.contains(&chat.chat_id)));
    sources.private |= wanted
        .iter()
        .any(|id| chats.iter().all(|chat| chat.chat_id != *id));
    sources
}

/// The chats a digest's shown items were made from. A digest never links to a private chat, so
/// the links alone would call such a digest public; they only add the names of an item the
/// owner wrote into the text, which has no `chat_ids`.
pub(super) fn of_digest_items(items: &Value, chats: &[ChatInfo]) -> Sources {
    let shown = || {
        items
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item.get("removed").and_then(Value::as_bool) != Some(true))
    };
    let list = |item: &Value, key: &str| -> Vec<Value> {
        item.get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let ids: Vec<i64> = shown()
        .flat_map(|item| list(item, "chat_ids"))
        .filter_map(|id| id.as_i64())
        .collect();
    let links: Vec<Value> = shown().flat_map(|item| list(item, "links")).collect();
    let by_id = of_chat_ids(ids, chats);
    let by_link = of_links(links.iter().filter_map(Value::as_str), chats);
    let names: BTreeSet<String> = by_id.names.into_iter().chain(by_link.names).collect();
    Sources {
        names: names.into_iter().collect(),
        private: by_id.private || by_link.private,
    }
}

pub(super) fn of_links<'a>(
    links: impl IntoIterator<Item = &'a str>,
    chats: &[ChatInfo],
) -> Sources {
    let found: Vec<&ChatInfo> = links
        .into_iter()
        .filter_map(|link| matching(link, chats))
        .collect();
    collect(found.into_iter())
}

fn collect<'a>(chats: impl Iterator<Item = &'a ChatInfo>) -> Sources {
    let mut names = BTreeSet::new();
    let mut private = false;
    for chat in chats {
        names.insert(chat.label());
        private |= chat.local_only;
    }
    Sources {
        names: names.into_iter().collect(),
        private,
    }
}

fn matching<'a>(link: &str, chats: &'a [ChatInfo]) -> Option<&'a ChatInfo> {
    let rest = link
        .strip_prefix("https://t.me/")
        .or_else(|| link.strip_prefix("http://t.me/"))?;
    let mut parts = rest.split('/');
    let first = parts.next()?;
    if first == "c" {
        let digits = parts.next()?;
        return chats.iter().find(|chat| {
            let id = chat.chat_id.to_string();
            id == digits || id == format!("-100{digits}")
        });
    }
    chats.iter().find(|chat| {
        chat.username
            .as_deref()
            .is_some_and(|username| username.eq_ignore_ascii_case(first))
    })
}
