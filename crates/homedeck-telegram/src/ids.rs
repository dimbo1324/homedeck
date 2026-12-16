//! Marked chat ids, as Telethon's `get_peer_id` writes them: users as they are, basic groups
//! negative, channels and supergroups `-100…`.

pub use homedeck_chats::refs::{CHANNEL_ID_BASE, message_link};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeerKind {
    User,
    Group,
    Channel,
}

pub fn marked_id(kind: PeerKind, bare: i64) -> i64 {
    match kind {
        PeerKind::User => bare,
        PeerKind::Group => -bare,
        PeerKind::Channel => -(CHANNEL_ID_BASE + bare),
    }
}

#[cfg(test)]
pub fn split_marked(marked: i64) -> (PeerKind, i64) {
    if marked >= 0 {
        (PeerKind::User, marked)
    } else if marked <= -CHANNEL_ID_BASE {
        (PeerKind::Channel, -marked - CHANNEL_ID_BASE)
    } else {
        (PeerKind::Group, -marked)
    }
}
