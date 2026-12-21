//! The identity of the invented chat `hdctl check` writes to prove the system works after an
//! update. It is a constant of the server on purpose: the control API purges exactly this chat
//! and takes no id from anyone, so the purge cannot be pointed at a real one.
//!
//! No real chat can have this id. Telegram's ids are at most 52 bits wide, which makes the
//! lowest marked id of a channel about -4.5e15; this one is below it. The folder name is
//! `<slug>_<chat_id>` like every chat folder of the archive.

/// Below every id Telegram can give a user, a group, a supergroup or a channel.
pub const CHAT_ID: i64 = -9_000_000_000_000_001;

pub const TITLE: &str = "HomeDeck selfcheck";

/// What `homedeck_chats::textnorm::slugify(TITLE)` makes of the title.
pub const SLUG: &str = "homedeck_selfcheck";

/// The most messages the chat ever holds; the purge and the check both stay inside it.
pub const MESSAGES: i64 = 8;

pub fn folder_name() -> String {
    format!("{SLUG}_{CHAT_ID}")
}

pub fn is_reserved(chat_id: i64) -> bool {
    chat_id == CHAT_ID
}

#[cfg(test)]
mod tests;
