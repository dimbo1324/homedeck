use std::collections::HashMap;
use std::time::Duration;

use grammers_client::client::UpdateStream;
use grammers_client::media::Media;
use grammers_client::peer::Peer;
use grammers_client::session::Session;
use grammers_client::session::types::{PeerId, PeerKind, PeerRef};
use grammers_client::tl;
use grammers_client::update::Update;
use grammers_client::{Client, InvocationError};

use crate::session::RusqliteSession;

#[derive(Debug, thiserror::Error)]
pub enum GatewayError {
    #[error("flood wait {0} s")]
    FloodWait(u32),
    #[error("access to the chat was lost")]
    AccessLost,
    #[error("the session was revoked")]
    SessionRevoked,
    #[error("network or transport failure")]
    Network,
    #[error("timed out")]
    Timeout,
    #[error("no cached access hash for chat {0}")]
    UnknownPeer(i64),
    #[error("telegram error {code} {name}")]
    Rpc { code: i32, name: String },
    #[error("unexpected response: {0}")]
    Unexpected(&'static str),
}

pub fn classify(err: &InvocationError) -> GatewayError {
    match err {
        InvocationError::Rpc(rpc) => {
            if rpc.code == 420 {
                return GatewayError::FloodWait(rpc.value.unwrap_or(0));
            }
            if rpc.code == 401
                || rpc.is("AUTH_KEY_UNREGISTERED")
                || rpc.is("SESSION_REVOKED")
                || rpc.is("SESSION_EXPIRED")
                || rpc.is("USER_DEACTIVATED*")
                || rpc.is("AUTH_KEY_DUPLICATED")
            {
                return GatewayError::SessionRevoked;
            }
            if rpc.is("CHANNEL_PRIVATE")
                || rpc.is("CHANNEL_INVALID")
                || rpc.is("CHAT_FORBIDDEN")
                || rpc.is("CHAT_INVALID")
                || rpc.is("USER_BANNED_IN_CHANNEL")
                || rpc.is("PEER_ID_INVALID")
            {
                return GatewayError::AccessLost;
            }
            GatewayError::Rpc {
                code: rpc.code,
                name: rpc.name.clone(),
            }
        }
        InvocationError::Io(_)
        | InvocationError::Transport(_)
        | InvocationError::Deserialize(_)
        | InvocationError::Authentication(_)
        | InvocationError::Dropped(_) => GatewayError::Network,
        InvocationError::Session(_) | InvocationError::InvalidDc => {
            GatewayError::Unexpected("session or dc")
        }
    }
}

pub const CALL_TIMEOUT: Duration = Duration::from_secs(60);

pub async fn call<T>(
    fut: impl std::future::Future<Output = Result<T, InvocationError>>,
) -> Result<T, GatewayError> {
    match tokio::time::timeout(CALL_TIMEOUT, fut).await {
        Err(_) => Err(GatewayError::Timeout),
        Ok(Err(e)) => Err(classify(&e)),
        Ok(Ok(v)) => Ok(v),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatKind {
    BasicGroup,
    Supergroup,
    Channel,
    Gigagroup,
    Monoforum,
    Private,
    Bot,
}

#[derive(Clone, Debug)]
pub struct DialogInfo {
    pub marked_id: i64,
    pub title: String,
    pub username: Option<String>,
    pub kind: ChatKind,
    pub forum: bool,
    pub left: bool,
    pub kicked_or_forbidden: bool,
    pub restricted: bool,
    pub deactivated: bool,
    pub migrated_to_marked_id: Option<i64>,
}

pub async fn list_dialogs(client: &Client) -> Result<Vec<DialogInfo>, GatewayError> {
    let mut out = Vec::new();
    let mut iter = client.iter_dialogs();
    while let Some(dialog) = call(iter.next()).await? {
        let marked_id = match dialog.peer_id().bot_api_dialog_id() {
            Some(id) => id,
            None => continue,
        };
        let mut info = DialogInfo {
            marked_id,
            title: dialog.peer().name().unwrap_or_default().to_owned(),
            username: dialog.peer().username().map(str::to_owned),
            kind: ChatKind::Private,
            forum: false,
            left: false,
            kicked_or_forbidden: false,
            restricted: false,
            deactivated: false,
            migrated_to_marked_id: None,
        };
        match dialog.peer() {
            Peer::User(user) => {
                info.kind = if user.is_bot() {
                    ChatKind::Bot
                } else {
                    ChatKind::Private
                };
            }
            Peer::Group(group) => match &group.raw {
                tl::enums::Chat::Chat(chat) => {
                    info.kind = ChatKind::BasicGroup;
                    info.left = chat.left;
                    info.deactivated = chat.deactivated;
                    if let Some(tl::enums::InputChannel::Channel(c)) = &chat.migrated_to {
                        info.migrated_to_marked_id =
                            PeerId::channel(c.channel_id).and_then(PeerId::bot_api_dialog_id);
                    }
                }
                tl::enums::Chat::Forbidden(_) => {
                    info.kind = ChatKind::BasicGroup;
                    info.kicked_or_forbidden = true;
                }
                tl::enums::Chat::Empty(_) => info.kind = ChatKind::BasicGroup,
                tl::enums::Chat::Channel(channel) => {
                    info.kind = if channel.monoforum {
                        ChatKind::Monoforum
                    } else if channel.gigagroup {
                        ChatKind::Gigagroup
                    } else {
                        ChatKind::Supergroup
                    };
                    info.forum = channel.forum;
                    info.left = channel.left;
                    info.restricted = channel.restricted;
                }
                tl::enums::Chat::ChannelForbidden(_) => {
                    info.kind = ChatKind::Supergroup;
                    info.kicked_or_forbidden = true;
                }
                tl::enums::Chat::CommunityForbidden(_) | tl::enums::Chat::Community(_) => {
                    info.kind = ChatKind::Monoforum;
                }
            },
            Peer::Channel(channel) => {
                info.kind = ChatKind::Channel;
                info.left = channel.raw.left;
                info.restricted = channel.raw.restricted;
                info.kicked_or_forbidden = channel.raw.stories_unavailable
                    && channel.raw.photo == tl::enums::ChatPhoto::Empty
                    && channel.raw.date == 0;
            }
            Peer::Community(_) => info.kind = ChatKind::Monoforum,
        }
        out.push(info);
    }
    Ok(out)
}

pub async fn peer_ref_for(
    session: &RusqliteSession,
    marked_id: i64,
) -> Result<PeerRef, GatewayError> {
    let id = PeerId::from_bot_api_dialog_id(marked_id)
        .ok_or(GatewayError::Unexpected("bad marked id"))?;
    match session.peer_ref(id).await {
        Ok(Some(peer_ref)) => Ok(peer_ref),
        Ok(None) => Err(GatewayError::UnknownPeer(marked_id)),
        Err(_) => Err(GatewayError::Unexpected("session")),
    }
}

pub struct RawPage {
    pub messages: Vec<tl::enums::Message>,
    pub users: Vec<tl::enums::User>,
    pub chats: Vec<tl::enums::Chat>,
    pub total: Option<i32>,
}

fn unpack(res: tl::enums::messages::Messages) -> Result<RawPage, GatewayError> {
    use tl::enums::messages::Messages as M;
    match res {
        M::Messages(m) => Ok(RawPage {
            total: Some(m.messages.len() as i32),
            messages: m.messages,
            users: m.users,
            chats: m.chats,
        }),
        M::Slice(m) => Ok(RawPage {
            total: Some(m.count),
            messages: m.messages,
            users: m.users,
            chats: m.chats,
        }),
        M::ChannelMessages(m) => Ok(RawPage {
            total: Some(m.count),
            messages: m.messages,
            users: m.users,
            chats: m.chats,
        }),
        M::NotModified(_) => Err(GatewayError::Unexpected("messages.notModified")),
    }
}

pub async fn history_before(
    client: &Client,
    peer: PeerRef,
    before_id: i32,
    min_id: i32,
    limit: i32,
) -> Result<RawPage, GatewayError> {
    let request = tl::functions::messages::GetHistory {
        peer: peer.into(),
        offset_id: before_id,
        offset_date: 0,
        add_offset: 0,
        limit: limit.clamp(1, 100),
        max_id: 0,
        min_id,
        hash: 0,
    };
    unpack(call(client.invoke(&request)).await?)
}

pub async fn history_after(
    client: &Client,
    peer: PeerRef,
    after_id: i32,
    limit: i32,
) -> Result<RawPage, GatewayError> {
    let limit = limit.clamp(1, 100);
    let request = tl::functions::messages::GetHistory {
        peer: peer.into(),
        offset_id: after_id,
        offset_date: 0,
        add_offset: -limit,
        limit,
        max_id: 0,
        min_id: after_id,
        hash: 0,
    };
    let mut page = unpack(call(client.invoke(&request)).await?)?;
    page.messages.reverse();
    Ok(page)
}

pub async fn messages_by_id(
    client: &Client,
    peer: PeerRef,
    ids: &[i32],
) -> Result<Vec<Option<tl::enums::Message>>, GatewayError> {
    let input: Vec<tl::enums::InputMessage> = ids
        .iter()
        .map(|&id| tl::enums::InputMessage::Id(tl::types::InputMessageId { id }))
        .collect();
    let res = if peer.id.kind() == PeerKind::Channel {
        call(client.invoke(&tl::functions::channels::GetMessages {
            channel: peer.into(),
            id: input,
        }))
        .await?
    } else {
        call(client.invoke(&tl::functions::messages::GetMessages { id: input })).await?
    };
    let page = unpack(res)?;
    let mut by_id: HashMap<i32, tl::enums::Message> = HashMap::new();
    for message in page.messages {
        let (id, in_chat) = match &message {
            tl::enums::Message::Empty(_) => continue,
            tl::enums::Message::Message(m) => (m.id, PeerId::from(&m.peer_id) == peer.id),
            tl::enums::Message::Service(m) => (m.id, PeerId::from(&m.peer_id) == peer.id),
        };
        if in_chat {
            by_id.insert(id, message);
        }
    }
    Ok(ids.iter().map(|id| by_id.remove(id)).collect())
}

#[derive(Debug)]
pub enum UpdateEvent {
    New(tl::enums::Message),
    Edited(tl::enums::Message),
    Deleted {
        channel_id: Option<i64>,
        ids: Vec<i32>,
    },
    ConnectionLost,
}

pub async fn next_event(stream: &mut UpdateStream) -> Result<Option<UpdateEvent>, GatewayError> {
    loop {
        let update = stream.next().await.map_err(|e| classify(&e))?;
        match update {
            Update::NewMessage(m) => return Ok(Some(UpdateEvent::New(m.raw_message()))),
            Update::MessageEdited(m) => return Ok(Some(UpdateEvent::Edited(m.raw_message()))),
            Update::MessageDeleted(d) => {
                return Ok(Some(UpdateEvent::Deleted {
                    channel_id: d.channel_id(),
                    ids: d.into_messages(),
                }));
            }
            _ => continue,
        }
    }
}

trait RawMessage {
    fn raw_message(&self) -> tl::enums::Message;
}

impl RawMessage for grammers_client::update::Message {
    fn raw_message(&self) -> tl::enums::Message {
        self.raw.clone().into_message()
    }
}

trait IntoMessage {
    fn into_message(self) -> tl::enums::Message;
}

impl IntoMessage for tl::enums::Update {
    fn into_message(self) -> tl::enums::Message {
        match self {
            tl::enums::Update::NewMessage(u) => u.message,
            tl::enums::Update::NewChannelMessage(u) => u.message,
            tl::enums::Update::EditMessage(u) => u.message,
            tl::enums::Update::EditChannelMessage(u) => u.message,
            _ => unreachable!("only message updates are wrapped by update::Message"),
        }
    }
}

pub struct DownloadOutcome {
    pub bytes: u64,
    pub completed: bool,
}

pub async fn download_streaming(
    client: &Client,
    media: &Media,
    limit_bytes: u64,
    mut write: impl FnMut(&[u8]) -> std::io::Result<()>,
    cancelled: impl Fn() -> bool,
) -> Result<DownloadOutcome, GatewayError> {
    let mut iter = client.iter_download(media);
    let mut bytes = 0u64;
    while let Some(chunk) = call(iter.next()).await? {
        if cancelled() {
            return Ok(DownloadOutcome {
                bytes,
                completed: false,
            });
        }
        bytes += chunk.len() as u64;
        if bytes > limit_bytes {
            return Ok(DownloadOutcome {
                bytes,
                completed: false,
            });
        }
        write(&chunk).map_err(|_| GatewayError::Unexpected("sink"))?;
    }
    Ok(DownloadOutcome {
        bytes,
        completed: true,
    })
}

const CHUNK: i32 = 512 * 1024;

pub async fn download_raw(
    client: &Client,
    session: &RusqliteSession,
    media: &Media,
    limit_bytes: u64,
    mut write: impl FnMut(&[u8]) -> std::io::Result<()>,
    cancelled: impl Fn() -> bool,
) -> Result<DownloadOutcome, GatewayError> {
    use grammers_client::media::Downloadable;

    match Downloadable::size(media) {
        Some(size) if size as u64 <= limit_bytes => {}
        _ => {
            return Ok(DownloadOutcome {
                bytes: 0,
                completed: false,
            });
        }
    }
    let location = media
        .to_raw_input_location()
        .ok_or(GatewayError::Unexpected("not downloadable"))?;
    let home = session
        .home_dc_id()
        .map_err(|_| GatewayError::Unexpected("session"))?;
    let mut dc = media.dc_id().unwrap_or(home);
    let mut offset: i64 = 0;
    let mut bytes = 0u64;
    let mut auth_copied = false;
    let mut migrations = 0u8;
    loop {
        if cancelled() {
            return Ok(DownloadOutcome {
                bytes,
                completed: false,
            });
        }
        let request = tl::functions::upload::GetFile {
            precise: false,
            cdn_supported: false,
            location: location.clone(),
            offset,
            limit: CHUNK,
        };
        match tokio::time::timeout(CALL_TIMEOUT, client.invoke_in_dc(dc, &request)).await {
            Err(_) => return Err(GatewayError::Timeout),
            Ok(Ok(tl::enums::upload::File::File(file))) => {
                let n = file.bytes.len() as u64;
                bytes += n;
                if bytes > limit_bytes {
                    return Ok(DownloadOutcome {
                        bytes,
                        completed: false,
                    });
                }
                write(&file.bytes).map_err(|_| GatewayError::Unexpected("sink"))?;
                offset += n as i64;
                if n < CHUNK as u64 {
                    return Ok(DownloadOutcome {
                        bytes,
                        completed: true,
                    });
                }
            }
            Ok(Ok(tl::enums::upload::File::CdnRedirect(_))) => {
                return Err(GatewayError::Unexpected("cdn redirect"));
            }
            Ok(Err(InvocationError::Rpc(rpc))) if rpc.code == 303 && migrations < 3 => {
                dc = rpc
                    .value
                    .ok_or(GatewayError::Unexpected("migrate without dc"))?
                    as i32;
                migrations += 1;
            }
            Ok(Err(InvocationError::Rpc(rpc)))
                if rpc.is("AUTH_KEY_UNREGISTERED") && dc != home && !auth_copied =>
            {
                let exported =
                    call(client.invoke(&tl::functions::auth::ExportAuthorization { dc_id: dc }))
                        .await?;
                let tl::enums::auth::ExportedAuthorization::Authorization(exported) = exported;
                call(client.invoke_in_dc(
                    dc,
                    &tl::functions::auth::ImportAuthorization {
                        id: exported.id,
                        bytes: exported.bytes,
                    },
                ))
                .await?;
                auth_copied = true;
            }
            Ok(Err(e)) => return Err(classify(&e)),
        }
    }
}
