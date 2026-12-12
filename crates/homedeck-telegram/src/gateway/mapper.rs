//! A message as the library hands it over (`MessageView`, a flat copy of the wire fields) to
//! the archive's record. Pure: the one place where Telegram's shapes meet ChatImport's.

use homedeck_chats::{MediaInfo, MessageRecord, UtcSeconds};

use crate::ids::message_link;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MediaKind {
    Photo,
    Sticker,
    Voice,
    VideoNote,
    Video,
    Audio,
    Document,
}

impl MediaKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Photo => "photo",
            Self::Sticker => "sticker",
            Self::Voice => "voice",
            Self::VideoNote => "video_note",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Document => "document",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct MediaView {
    pub kind: Option<MediaKind>,
    pub mime: Option<String>,
    pub size: Option<i64>,
    pub duration: Option<f64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub file_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct MessageView {
    pub chat_id: i64,
    pub id: i64,
    pub date: i64,
    pub edit_date: Option<i64>,
    pub text: String,
    pub sender_id: Option<i64>,
    pub sender_name: Option<String>,
    pub sender_username: Option<String>,
    pub reply_to_msg_id: Option<i64>,
    pub reply_to_top_id: Option<i64>,
    pub forum_topic: bool,
    pub grouped_id: Option<i64>,
    pub forwarded: bool,
    /// The wire name of the service action (`ChatAddUser`), when the message is one.
    pub service_action: Option<String>,
    pub media: Option<MediaView>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MapOptions<'a> {
    pub fetched_at: UtcSeconds,
    pub include_sender_names: bool,
    pub chat_username: Option<&'a str>,
}

const SERVICE_KINDS: [(&str, &str); 17] = [
    ("ChatAddUser", "join"),
    ("ChatJoinedByLink", "join"),
    ("ChatJoinedByRequest", "join"),
    ("ChatDeleteUser", "leave"),
    ("PinMessage", "pin"),
    ("ChatEditTitle", "title_change"),
    ("ChatEditPhoto", "photo_change"),
    ("ChatDeletePhoto", "delete_photo"),
    ("ChatCreate", "created"),
    ("ChannelCreate", "created"),
    ("ChatMigrateTo", "migrate"),
    ("ChannelMigrateFrom", "migrate"),
    ("TopicCreate", "topic_create"),
    ("TopicEdit", "topic_edit"),
    ("PhoneCall", "call"),
    ("GroupCall", "call"),
    ("GroupCallScheduled", "call"),
];

pub(crate) fn service_kind(action: &str) -> &'static str {
    SERVICE_KINDS
        .iter()
        .find(|(name, _)| *name == action)
        .map_or("other", |(_, kind)| kind)
}

fn reply_and_topic(view: &MessageView) -> (Option<i64>, Option<i64>) {
    if !view.forum_topic {
        return (view.reply_to_msg_id, None);
    }
    let topic = view.reply_to_top_id.or(view.reply_to_msg_id);
    let reply = if view.reply_to_msg_id == topic {
        None
    } else {
        view.reply_to_msg_id
    };
    (reply, topic)
}

fn map_media(view: &MessageView) -> Option<MediaInfo> {
    if view.service_action.is_some() {
        return None;
    }
    let media = view.media.as_ref()?;
    let kind = media.kind?;
    Some(MediaInfo {
        kind: kind.as_str().to_string(),
        mime: media.mime.clone(),
        size: media.size,
        duration: media.duration.map(|seconds| seconds as i64),
        width: media.width,
        height: media.height,
        file_name: media.file_name.clone(),
        file: None,
    })
}

pub(crate) fn map_message(view: &MessageView, options: &MapOptions<'_>) -> MessageRecord {
    let (reply_to_msg_id, topic_id) = reply_and_topic(view);
    let names = options.include_sender_names;
    MessageRecord {
        chat_id: view.chat_id,
        msg_id: view.id,
        date: UtcSeconds(view.date),
        fetched_at: options.fetched_at,
        text: view.text.clone(),
        edit_date: view.edit_date.map(UtcSeconds),
        sender_id: view.sender_id,
        sender_name: view.sender_name.clone().filter(|_| names),
        sender_username: view.sender_username.clone().filter(|_| names),
        reply_to_msg_id,
        topic_id,
        grouped_id: view.grouped_id,
        forwarded: view.forwarded,
        service: view
            .service_action
            .as_deref()
            .map(|action| service_kind(action).to_string()),
        link: message_link(view.chat_id, options.chat_username, view.id),
        media: map_media(view),
    }
}
