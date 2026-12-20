//! Links to messages, and the one rule about who may see which (spec §6.11.6): a public
//! chat's message has a `t.me/<username>/<id>` link anyone can open; a private chat's
//! `t.me/c/<id>/<msg>` opens only for a member, and never appears in a published digest.

/// The public link of a message, when its chat has a username.
pub fn public_message_link(username: Option<&str>, msg_id: i64) -> Option<String> {
    let username = username?.trim().trim_start_matches('@');
    (!username.is_empty()).then(|| format!("https://t.me/{username}/{msg_id}"))
}

/// A link that opens for a member of the chat: public when possible, else `t.me/c/…`,
/// which takes the channel id without its `-100` prefix. For the owner's eyes only.
pub fn member_message_link(chat_id: i64, username: Option<&str>, msg_id: i64) -> String {
    if let Some(link) = public_message_link(username, msg_id) {
        return link;
    }
    let internal = chat_id
        .checked_neg()
        .map(|positive| positive.to_string())
        .and_then(|digits| digits.strip_prefix("100").map(str::to_string))
        .unwrap_or_else(|| chat_id.unsigned_abs().to_string());
    format!("https://t.me/c/{internal}/{msg_id}")
}

#[cfg(test)]
mod tests;
