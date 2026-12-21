use std::collections::BTreeSet;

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

pub(super) fn of_chat_ids(chat_ids: impl IntoIterator<Item = i64>, chats: &[ChatInfo]) -> Sources {
    let wanted: BTreeSet<i64> = chat_ids.into_iter().collect();
    collect(chats.iter().filter(|chat| wanted.contains(&chat.chat_id)))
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
