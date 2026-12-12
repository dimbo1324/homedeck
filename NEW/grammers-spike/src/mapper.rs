use std::collections::HashMap;

use grammers_client::session::types::PeerId;
use grammers_client::tl;

#[derive(Debug, Clone, PartialEq)]
pub enum MediaKind {
    Photo,
    Voice,
    VideoNote,
    Video,
    Audio,
    Sticker,
    Document,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    pub kind: MediaKind,
    pub mime: Option<String>,
    pub size: Option<i64>,
    pub duration_s: Option<f64>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub file_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Record {
    pub chat_marked_id: i64,
    pub id: i32,
    pub date: i32,
    pub edit_date: Option<i32>,
    pub text: String,
    pub sender_marked_id: Option<i64>,
    pub sender_name: Option<String>,
    pub sender_username: Option<String>,
    pub reply_to_id: Option<i32>,
    pub topic_id: Option<i32>,
    pub grouped_id: Option<i64>,
    pub forwarded: bool,
    pub service_action: Option<String>,
    pub media: Option<MediaInfo>,
}

pub struct Directory {
    users: HashMap<i64, (String, Option<String>)>,
    chats: HashMap<i64, String>,
}

impl Directory {
    pub fn new(users: &[tl::enums::User], chats: &[tl::enums::Chat]) -> Self {
        let mut u = HashMap::new();
        for user in users {
            if let tl::enums::User::User(user) = user {
                let name = [user.first_name.as_deref(), user.last_name.as_deref()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" ");
                let username = user.username.clone().or_else(|| {
                    user.usernames.as_ref().and_then(|list| {
                        list.iter().find_map(|tl::enums::Username::Username(n)| {
                            n.active.then(|| n.username.clone())
                        })
                    })
                });
                u.insert(user.id, (name, username));
            }
        }
        let mut c = HashMap::new();
        for chat in chats {
            match chat {
                tl::enums::Chat::Chat(x) => {
                    c.insert(
                        PeerId::chat(x.id)
                            .and_then(PeerId::bot_api_dialog_id)
                            .unwrap_or(0),
                        x.title.clone(),
                    );
                }
                tl::enums::Chat::Channel(x) => {
                    c.insert(
                        PeerId::channel(x.id)
                            .and_then(PeerId::bot_api_dialog_id)
                            .unwrap_or(0),
                        x.title.clone(),
                    );
                }
                _ => {}
            }
        }
        Self { users: u, chats: c }
    }
}

pub fn map_message(message: &tl::enums::Message, dir: &Directory) -> Option<Record> {
    match message {
        tl::enums::Message::Empty(_) => None,
        tl::enums::Message::Message(m) => {
            let chat = PeerId::from(&m.peer_id);
            let sender = m.from_id.as_ref().map(PeerId::from).or_else(|| {
                (chat.kind() == grammers_client::session::types::PeerKind::User).then_some(chat)
            });
            let (name, username) = sender_display(sender, m.post_author.as_deref(), dir);
            Some(Record {
                chat_marked_id: chat.bot_api_dialog_id()?,
                id: m.id,
                date: m.date,
                edit_date: m.edit_date,
                text: m.message.clone(),
                sender_marked_id: sender.and_then(PeerId::bot_api_dialog_id),
                sender_name: name,
                sender_username: username,
                reply_to_id: reply_id(m.reply_to.as_ref()),
                topic_id: topic_id(m.reply_to.as_ref()),
                grouped_id: m.grouped_id,
                forwarded: m.fwd_from.is_some(),
                service_action: None,
                media: m.media.as_ref().and_then(map_media),
            })
        }
        tl::enums::Message::Service(m) => {
            let chat = PeerId::from(&m.peer_id);
            let sender = m.from_id.as_ref().map(PeerId::from);
            let (name, username) = sender_display(sender, None, dir);
            let topic = match &m.action {
                tl::enums::MessageAction::TopicCreate(_) => Some(m.id),
                _ => topic_id(m.reply_to.as_ref()),
            };
            Some(Record {
                chat_marked_id: chat.bot_api_dialog_id()?,
                id: m.id,
                date: m.date,
                edit_date: None,
                text: String::new(),
                sender_marked_id: sender.and_then(PeerId::bot_api_dialog_id),
                sender_name: name,
                sender_username: username,
                reply_to_id: reply_id(m.reply_to.as_ref()),
                topic_id: topic,
                grouped_id: None,
                forwarded: false,
                service_action: Some(action_name(&m.action)),
                media: None,
            })
        }
    }
}

fn sender_display(
    sender: Option<PeerId>,
    post_author: Option<&str>,
    dir: &Directory,
) -> (Option<String>, Option<String>) {
    let Some(sender) = sender else {
        return (post_author.map(str::to_owned), None);
    };
    match sender.kind() {
        grammers_client::session::types::PeerKind::User => {
            match sender.bare_id().and_then(|id| dir.users.get(&id)) {
                Some((name, username)) => (Some(name.clone()), username.clone()),
                None => (None, None),
            }
        }
        _ => (
            sender
                .bot_api_dialog_id()
                .and_then(|id| dir.chats.get(&id).cloned())
                .or_else(|| post_author.map(str::to_owned)),
            None,
        ),
    }
}

fn reply_id(header: Option<&tl::enums::MessageReplyHeader>) -> Option<i32> {
    match header {
        Some(tl::enums::MessageReplyHeader::Header(h)) => h.reply_to_msg_id,
        _ => None,
    }
}

fn topic_id(header: Option<&tl::enums::MessageReplyHeader>) -> Option<i32> {
    match header {
        Some(tl::enums::MessageReplyHeader::Header(h)) if h.forum_topic => {
            h.reply_to_top_id.or(h.reply_to_msg_id)
        }
        _ => None,
    }
}

fn action_name(action: &tl::enums::MessageAction) -> String {
    let debug = format!("{action:?}");
    debug
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or("Unknown")
        .to_owned()
}

fn map_media(media: &tl::enums::MessageMedia) -> Option<MediaInfo> {
    match media {
        tl::enums::MessageMedia::Photo(p) => {
            let (mut w, mut h, mut size) = (None, None, None);
            if let Some(tl::enums::Photo::Photo(photo)) = &p.photo {
                for s in &photo.sizes {
                    match s {
                        tl::enums::PhotoSize::Size(s)
                            if size.is_none_or(|cur| (s.size as i64) > cur) =>
                        {
                            w = Some(s.w);
                            h = Some(s.h);
                            size = Some(s.size as i64);
                        }
                        tl::enums::PhotoSize::Progressive(s) => {
                            let biggest = s.sizes.iter().copied().max().map(i64::from);
                            if biggest > size {
                                w = Some(s.w);
                                h = Some(s.h);
                                size = biggest;
                            }
                        }
                        _ => {}
                    }
                }
            }
            Some(MediaInfo {
                kind: MediaKind::Photo,
                mime: None,
                size,
                duration_s: None,
                width: w,
                height: h,
                file_name: None,
            })
        }
        tl::enums::MessageMedia::Document(d) => {
            let Some(tl::enums::Document::Document(doc)) = &d.document else {
                return Some(MediaInfo {
                    kind: MediaKind::Other,
                    mime: None,
                    size: None,
                    duration_s: None,
                    width: None,
                    height: None,
                    file_name: None,
                });
            };
            let mut info = MediaInfo {
                kind: MediaKind::Document,
                mime: Some(doc.mime_type.clone()),
                size: Some(doc.size),
                duration_s: None,
                width: None,
                height: None,
                file_name: None,
            };
            for attribute in &doc.attributes {
                match attribute {
                    tl::enums::DocumentAttribute::Filename(f) => {
                        info.file_name = Some(f.file_name.clone())
                    }
                    tl::enums::DocumentAttribute::ImageSize(i) => {
                        info.width = Some(i.w);
                        info.height = Some(i.h);
                    }
                    tl::enums::DocumentAttribute::Video(v) => {
                        info.duration_s = Some(v.duration);
                        info.width = Some(v.w);
                        info.height = Some(v.h);
                        info.kind = if v.round_message {
                            MediaKind::VideoNote
                        } else {
                            MediaKind::Video
                        };
                    }
                    tl::enums::DocumentAttribute::Audio(a) => {
                        info.duration_s = Some(f64::from(a.duration));
                        info.kind = if a.voice {
                            MediaKind::Voice
                        } else {
                            MediaKind::Audio
                        };
                    }
                    tl::enums::DocumentAttribute::Sticker(_) => info.kind = MediaKind::Sticker,
                    _ => {}
                }
            }
            Some(info)
        }
        _ => None,
    }
}
