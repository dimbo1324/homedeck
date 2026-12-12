//! The thin layer over the library's raw types: a wire message into a `MessageView`, a dialog
//! into a `DialogInfo`. Nothing here decides anything; the rules live in `mapper.rs`.

use std::collections::HashMap;

use grammers_client::peer::{Dialog, Peer};
use grammers_client::session::types::{PeerId, PeerKind};
use grammers_client::tl;

use super::mapper::{MediaKind, MediaView, MessageView};
use super::{DialogInfo, DialogKind};
use crate::ids::{PeerKind as Kind, marked_id};

pub(crate) struct Directory {
    users: HashMap<i64, (String, Option<String>)>,
    chats: HashMap<i64, String>,
}

fn marked(peer: PeerId) -> Option<i64> {
    peer.bot_api_dialog_id()
}

impl Directory {
    pub(crate) fn new(users: &[tl::enums::User], chats: &[tl::enums::Chat]) -> Self {
        let mut known_users = HashMap::new();
        for user in users {
            if let tl::enums::User::User(user) = user {
                let name = [user.first_name.as_deref(), user.last_name.as_deref()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" ");
                let username = user.username.clone().or_else(|| {
                    user.usernames.as_ref().and_then(|list| {
                        list.iter()
                            .find_map(|tl::enums::Username::Username(entry)| {
                                entry.active.then(|| entry.username.clone())
                            })
                    })
                });
                known_users.insert(user.id, (name, username));
            }
        }
        let mut known_chats = HashMap::new();
        for chat in chats {
            match chat {
                tl::enums::Chat::Chat(chat) => {
                    known_chats.insert(marked_id(Kind::Group, chat.id), chat.title.clone());
                }
                tl::enums::Chat::Channel(channel) => {
                    known_chats.insert(marked_id(Kind::Channel, channel.id), channel.title.clone());
                }
                _ => {}
            }
        }
        Self {
            users: known_users,
            chats: known_chats,
        }
    }

    fn display(
        &self,
        sender: Option<PeerId>,
        post_author: Option<&str>,
    ) -> (Option<String>, Option<String>) {
        let Some(sender) = sender else {
            return (post_author.map(str::to_owned), None);
        };
        if sender.kind() == PeerKind::User {
            return match sender.bare_id().and_then(|id| self.users.get(&id)) {
                Some((name, username)) => (Some(name.clone()), username.clone()),
                None => (None, None),
            };
        }
        (
            marked(sender)
                .and_then(|id| self.chats.get(&id).cloned())
                .or_else(|| post_author.map(str::to_owned)),
            None,
        )
    }
}

pub(crate) fn view_of(message: &tl::enums::Message, directory: &Directory) -> Option<MessageView> {
    match message {
        tl::enums::Message::Empty(_) => None,
        tl::enums::Message::Message(message) => {
            let chat = PeerId::from(&message.peer_id);
            let sender = message
                .from_id
                .as_ref()
                .map(PeerId::from)
                .or_else(|| (chat.kind() == PeerKind::User).then_some(chat));
            let (sender_name, sender_username) =
                directory.display(sender, message.post_author.as_deref());
            let (reply_to_msg_id, reply_to_top_id, forum_topic) = match &message.reply_to {
                Some(tl::enums::MessageReplyHeader::Header(header)) => (
                    header.reply_to_msg_id.map(i64::from),
                    header.reply_to_top_id.map(i64::from),
                    header.forum_topic,
                ),
                _ => (None, None, false),
            };
            Some(MessageView {
                chat_id: marked(chat)?,
                id: i64::from(message.id),
                date: i64::from(message.date),
                edit_date: message.edit_date.map(i64::from),
                text: message.message.clone(),
                sender_id: sender.and_then(marked),
                sender_name,
                sender_username,
                reply_to_msg_id,
                reply_to_top_id,
                forum_topic,
                grouped_id: message.grouped_id,
                forwarded: message.fwd_from.is_some(),
                service_action: None,
                media: message.media.as_ref().and_then(media_view),
            })
        }
        tl::enums::Message::Service(message) => {
            let chat = PeerId::from(&message.peer_id);
            let sender = message.from_id.as_ref().map(PeerId::from);
            let (sender_name, sender_username) = directory.display(sender, None);
            let (reply_to_msg_id, reply_to_top_id, forum_topic) = match &message.reply_to {
                Some(tl::enums::MessageReplyHeader::Header(header)) => (
                    header.reply_to_msg_id.map(i64::from),
                    header.reply_to_top_id.map(i64::from),
                    header.forum_topic,
                ),
                _ => (None, None, false),
            };
            Some(MessageView {
                chat_id: marked(chat)?,
                id: i64::from(message.id),
                date: i64::from(message.date),
                sender_id: sender.and_then(marked),
                sender_name,
                sender_username,
                reply_to_msg_id,
                reply_to_top_id,
                forum_topic,
                service_action: Some(action_name(&message.action)),
                ..MessageView::default()
            })
        }
    }
}

/// The variant's name, which is all the archive records of an action (`ChatAddUser`).
fn action_name(action: &tl::enums::MessageAction) -> String {
    let debug = format!("{action:?}");
    debug
        .split(|character: char| !character.is_alphanumeric())
        .next()
        .unwrap_or("Unknown")
        .to_owned()
}

fn media_view(media: &tl::enums::MessageMedia) -> Option<MediaView> {
    match media {
        tl::enums::MessageMedia::Photo(photo) => {
            let (mut width, mut height, mut size) = (None, None, None::<i64>);
            if let Some(tl::enums::Photo::Photo(photo)) = &photo.photo {
                for candidate in &photo.sizes {
                    match candidate {
                        tl::enums::PhotoSize::Size(entry)
                            if size.is_none_or(|current| i64::from(entry.size) > current) =>
                        {
                            (width, height, size) = (
                                Some(i64::from(entry.w)),
                                Some(i64::from(entry.h)),
                                Some(i64::from(entry.size)),
                            );
                        }
                        tl::enums::PhotoSize::Progressive(entry) => {
                            let biggest = entry.sizes.iter().copied().max().map(i64::from);
                            if biggest > size {
                                (width, height, size) =
                                    (Some(i64::from(entry.w)), Some(i64::from(entry.h)), biggest);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Some(MediaView {
                kind: Some(MediaKind::Photo),
                size,
                width,
                height,
                ..MediaView::default()
            })
        }
        tl::enums::MessageMedia::Document(document) => {
            let Some(tl::enums::Document::Document(document)) = &document.document else {
                return Some(MediaView {
                    kind: Some(MediaKind::Document),
                    ..MediaView::default()
                });
            };
            let mut view = MediaView {
                kind: Some(MediaKind::Document),
                mime: Some(document.mime_type.clone()),
                size: Some(document.size),
                ..MediaView::default()
            };
            for attribute in &document.attributes {
                match attribute {
                    tl::enums::DocumentAttribute::Filename(entry) => {
                        view.file_name = Some(entry.file_name.clone())
                    }
                    tl::enums::DocumentAttribute::ImageSize(entry) => {
                        view.width = Some(i64::from(entry.w));
                        view.height = Some(i64::from(entry.h));
                    }
                    tl::enums::DocumentAttribute::Video(entry) => {
                        view.duration = Some(entry.duration);
                        view.width = Some(i64::from(entry.w));
                        view.height = Some(i64::from(entry.h));
                        view.kind = Some(if entry.round_message {
                            MediaKind::VideoNote
                        } else {
                            MediaKind::Video
                        });
                    }
                    tl::enums::DocumentAttribute::Audio(entry) => {
                        view.duration = Some(f64::from(entry.duration));
                        view.kind = Some(if entry.voice {
                            MediaKind::Voice
                        } else {
                            MediaKind::Audio
                        });
                    }
                    tl::enums::DocumentAttribute::Sticker(_) => {
                        view.kind = Some(MediaKind::Sticker)
                    }
                    _ => {}
                }
            }
            Some(view)
        }
        _ => None,
    }
}

fn dialog_from_chat(chat: &tl::enums::Chat) -> Option<DialogInfo> {
    let mut info = match chat {
        tl::enums::Chat::Chat(chat) => {
            let mut info = DialogInfo::new(
                marked_id(Kind::Group, chat.id),
                &chat.title,
                DialogKind::BasicGroup,
            );
            info.left = chat.left;
            info.deactivated = chat.deactivated;
            if let Some(tl::enums::InputChannel::Channel(channel)) = &chat.migrated_to {
                info.migrated_to = Some(marked_id(Kind::Channel, channel.channel_id));
            }
            info
        }
        tl::enums::Chat::Channel(channel) => {
            let kind = if channel.broadcast {
                DialogKind::Channel
            } else {
                DialogKind::Supergroup
            };
            let mut info =
                DialogInfo::new(marked_id(Kind::Channel, channel.id), &channel.title, kind);
            info.forum = channel.forum;
            info.left = channel.left;
            info.username = channel.username.clone();
            info
        }
        tl::enums::Chat::Forbidden(forbidden) => {
            let mut info = DialogInfo::new(
                marked_id(Kind::Group, forbidden.id),
                &forbidden.title,
                DialogKind::BasicGroup,
            );
            info.left = true;
            info
        }
        tl::enums::Chat::ChannelForbidden(forbidden) => {
            let kind = if forbidden.broadcast {
                DialogKind::Channel
            } else {
                DialogKind::Supergroup
            };
            let mut info = DialogInfo::new(
                marked_id(Kind::Channel, forbidden.id),
                &forbidden.title,
                kind,
            );
            info.left = true;
            info
        }
        _ => return None,
    };
    if info.username.is_none() {
        info.username = None;
    }
    Some(info)
}

pub(crate) fn dialog_of_chat(chat: &tl::enums::Chat) -> Option<DialogInfo> {
    dialog_from_chat(chat)
}

pub(crate) fn dialog_info(dialog: &Dialog) -> Option<DialogInfo> {
    let chat_id = marked(dialog.peer_id())?;
    let title = dialog.peer().name().unwrap_or_default().to_owned();
    let username = dialog.peer().username().map(str::to_owned);
    let mut info = match dialog.peer() {
        Peer::User(user) => DialogInfo::new(
            chat_id,
            &title,
            if user.is_bot() {
                DialogKind::Bot
            } else {
                DialogKind::Private
            },
        ),
        Peer::Group(group) => dialog_from_chat(&group.raw)
            .unwrap_or_else(|| DialogInfo::new(chat_id, &title, DialogKind::Other)),
        Peer::Channel(channel) => {
            let mut info = DialogInfo::new(chat_id, &title, DialogKind::Channel);
            info.left = channel.raw.left;
            info
        }
        Peer::Community(_) => DialogInfo::new(chat_id, &title, DialogKind::Other),
    };
    info.chat_id = chat_id;
    if !title.is_empty() {
        info.title = title;
    }
    info.username = username.or(info.username);
    Some(info)
}
