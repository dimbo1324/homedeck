//! The gateway over `grammers-client` 0.12.0, written from the offline spike (2026-12-11).
//! It has never talked to Telegram: everything here is compiled, not exercised, and the list
//! of what a live account must confirm is in `docs/__arch__/open-questions.md` (Q69).
//!
//! Rules it keeps: history, messages by id and downloads are raw requests, one per page; every
//! request has our own timeout; calls that can panic inside the library (sign-in, dialogs)
//! run as their own task so a panic is an error; nothing here sends, edits, deletes, joins
//! or marks as read; no message, name or number is logged.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use grammers_client::client::{LoginToken, PasswordToken, UpdateStream};
use grammers_client::sender::{
    AutoSleep, ConnectionParams, NoRetries, SenderPool, SenderPoolHandle, UpdatesConfiguration,
};
use grammers_client::session::Session;
use grammers_client::session::types::{PeerId, PeerKind, PeerRef};
use grammers_client::session::updates::UpdatesLike;
use grammers_client::update::Update;
use grammers_client::{Client, tl};
use homedeck_chats::MessageRecord;
use homedeck_chats::writer::Clock;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::MAX_PAGE;
use super::download::download;
use super::errors::{CALL_TIMEOUT, call, classify, classify_sign_in, guarded};
use super::mapper::{MapOptions, map_message};
use super::raw_view::{Directory, dialog_info, dialog_of_chat, view_of};
use super::{
    ChatEvent, DialogInfo, InviteCheck, MediaOutcome, MediaSink, SignInOutcome, TelegramGateway,
};
use crate::clock::SharedClock;
use crate::error::{GatewayError, Result as ServiceResult};
use crate::ids::{PeerKind as Kind, marked_id};
use crate::secret::SecretString;
use crate::session::RusqliteSession;

const STATE_SAVE_SECONDS: i64 = 30;

struct Live {
    client: Client,
    handle: SenderPoolHandle,
    runner: JoinHandle<()>,
}

pub(crate) struct GrammersGateway {
    session: Arc<RusqliteSession>,
    api_id: i32,
    api_hash: Option<SecretString>,
    flood_threshold: Duration,
    include_names: bool,
    clock: SharedClock,
    live: RefCell<Option<Rc<Live>>>,
    updates_rx: RefCell<Option<mpsc::Receiver<UpdatesLike>>>,
    stream: RefCell<Option<UpdateStream>>,
    login: RefCell<Option<LoginToken>>,
    password: RefCell<Option<PasswordToken>>,
    usernames: RefCell<HashMap<i64, Option<String>>>,
    attempts: Cell<u32>,
    last_save: Cell<i64>,
}

fn connection_params(flood_threshold: Duration) -> ConnectionParams {
    ConnectionParams {
        device_model: "HomeDeck".into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        retry_policy: if flood_threshold.is_zero() {
            Box::new(NoRetries)
        } else {
            Box::new(AutoSleep {
                tries: std::num::NonZeroU32::MIN,
                threshold: flood_threshold,
                io_errors_as_flood_of: None,
            })
        },
        ..Default::default()
    }
}

fn inside<T>(
    page: tl::enums::messages::Messages,
    build: impl FnOnce(Vec<tl::enums::Message>, Vec<tl::enums::User>, Vec<tl::enums::Chat>) -> T,
) -> Result<T, GatewayError> {
    use tl::enums::messages::Messages as M;
    match page {
        M::Messages(page) => Ok(build(page.messages, page.users, page.chats)),
        M::Slice(page) => Ok(build(page.messages, page.users, page.chats)),
        M::ChannelMessages(page) => Ok(build(page.messages, page.users, page.chats)),
        M::NotModified(_) => Err(GatewayError::Unexpected("messages.notModified")),
    }
}

impl GrammersGateway {
    pub(crate) fn new(
        session_path: &Path,
        archive_root: &Path,
        api_id: i32,
        api_hash: Option<SecretString>,
        flood_sleep_threshold: u32,
        include_names: bool,
        clock: SharedClock,
    ) -> ServiceResult<Self> {
        let session = Arc::new(RusqliteSession::open(session_path, Some(archive_root))?);
        Ok(Self {
            session,
            api_id,
            api_hash,
            flood_threshold: Duration::from_secs(u64::from(flood_sleep_threshold)),
            include_names,
            clock,
            live: RefCell::new(None),
            updates_rx: RefCell::new(None),
            stream: RefCell::new(None),
            login: RefCell::new(None),
            password: RefCell::new(None),
            usernames: RefCell::new(HashMap::new()),
            attempts: Cell::new(0),
            last_save: Cell::new(0),
        })
    }

    fn live(&self) -> Result<Rc<Live>, GatewayError> {
        self.live.borrow().clone().ok_or(GatewayError::Network)
    }

    fn build(&self) -> Rc<Live> {
        let pool = SenderPool::with_configuration(
            Arc::clone(&self.session),
            self.api_id,
            connection_params(self.flood_threshold),
        );
        let client = Client::new(pool.handle.clone());
        let handle = pool.handle.thin.clone();
        let runner = tokio::spawn(pool.runner.run());
        *self.updates_rx.borrow_mut() = Some(pool.updates);
        *self.stream.borrow_mut() = None;
        Rc::new(Live {
            client,
            handle,
            runner,
        })
    }

    async fn peer_ref(&self, chat_id: i64) -> Result<PeerRef, GatewayError> {
        let id = PeerId::from_bot_api_dialog_id(chat_id)
            .ok_or(GatewayError::Unexpected("bad marked id"))?;
        let found = self
            .session
            .peer_ref(id)
            .await
            .map_err(|_| GatewayError::Unexpected("session"))?;
        found.ok_or(GatewayError::UnknownPeer)
    }

    fn map_options(&self, chat_id: i64) -> (homedeck_chats::UtcSeconds, Option<String>) {
        let username = self.usernames.borrow().get(&chat_id).cloned().flatten();
        (self.clock.now(), username)
    }

    fn message_event(
        &self,
        message: &grammers_client::update::Message,
        edited: bool,
    ) -> Option<ChatEvent> {
        let inner: &grammers_client::message::Message = message;
        let mut view = view_of(&inner.raw, &Directory::new(&[], &[]))?;
        if let Some(sender) = inner.sender() {
            view.sender_name = sender.name().map(str::to_owned);
            view.sender_username = sender.username().map(str::to_owned);
        }
        let (fetched_at, username) = self.map_options(view.chat_id);
        let options = MapOptions {
            fetched_at,
            include_sender_names: self.include_names,
            chat_username: username.as_deref(),
        };
        let record = map_message(&view, &options);
        Some(if edited {
            ChatEvent::Edited(record)
        } else {
            ChatEvent::New(record)
        })
    }

    fn records(
        &self,
        chat_id: i64,
        messages: &[tl::enums::Message],
        directory: &Directory,
    ) -> Vec<MessageRecord> {
        let (fetched_at, username) = self.map_options(chat_id);
        let options = MapOptions {
            fetched_at,
            include_sender_names: self.include_names,
            chat_username: username.as_deref(),
        };
        messages
            .iter()
            .filter_map(|message| view_of(message, directory))
            .map(|view| map_message(&view, &options))
            .collect()
    }
}

impl TelegramGateway for GrammersGateway {
    async fn connect(&self) -> Result<(), GatewayError> {
        if self.live.borrow().is_none() {
            let live = self.build();
            *self.live.borrow_mut() = Some(live);
        }
        Ok(())
    }

    async fn reconnect(&self) -> Result<(), GatewayError> {
        let old = self.live.borrow_mut().take();
        if let Some(old) = old {
            old.handle.quit();
            old.runner.abort();
        }
        self.attempts.set(self.attempts.get() + 1);
        self.connect().await
    }

    async fn shutdown(&self) {
        let _ = self.save_update_state().await;
        let old = self.live.borrow_mut().take();
        if let Some(old) = old {
            old.handle.quit();
            old.runner.abort();
        }
    }

    async fn is_authorized(&self) -> Result<bool, GatewayError> {
        let client = self.live()?.client.clone();
        guarded(async move { call(client.is_authorized()).await }).await
    }

    async fn request_login_code(&self, phone: &str) -> Result<(), GatewayError> {
        let client = self.live()?.client.clone();
        let api_hash = self
            .api_hash
            .clone()
            .ok_or(GatewayError::Unexpected("api_hash is not set"))?;
        let phone = phone.to_string();
        let token =
            guarded(
                async move { call(client.request_login_code(&phone, api_hash.expose())).await },
            )
            .await?;
        *self.login.borrow_mut() = Some(token);
        Ok(())
    }

    async fn sign_in(&self, code: &str) -> Result<SignInOutcome, GatewayError> {
        let client = self.live()?.client.clone();
        let token = self
            .login
            .borrow_mut()
            .take()
            .ok_or(GatewayError::NoLoginInProgress)?;
        let code = code.to_string();
        let (outcome, token) = guarded(async move {
            let outcome = tokio::time::timeout(CALL_TIMEOUT, client.sign_in(&token, &code)).await;
            Ok((outcome, token))
        })
        .await?;
        match outcome {
            Err(_) => {
                *self.login.borrow_mut() = Some(token);
                Err(GatewayError::Timeout)
            }
            Ok(Ok(_)) => Ok(SignInOutcome::Authorized),
            Ok(Err(grammers_client::SignInError::PasswordRequired(password))) => {
                *self.password.borrow_mut() = Some(password);
                Ok(SignInOutcome::PasswordRequired)
            }
            Ok(Err(error)) => {
                *self.login.borrow_mut() = Some(token);
                Err(classify_sign_in(&error))
            }
        }
    }

    async fn check_password(&self, password: &SecretString) -> Result<(), GatewayError> {
        let client = self.live()?.client.clone();
        let token = self
            .password
            .borrow_mut()
            .take()
            .ok_or(GatewayError::NoLoginInProgress)?;
        let secret = password.clone();
        let outcome = guarded(async move {
            Ok(
                tokio::time::timeout(CALL_TIMEOUT, client.check_password(token, secret.expose()))
                    .await,
            )
        })
        .await?;
        match outcome {
            Err(_) => Err(GatewayError::Timeout),
            Ok(Ok(_)) => Ok(()),
            Ok(Err(grammers_client::SignInError::InvalidPassword(next))) => {
                *self.password.borrow_mut() = Some(next);
                Err(GatewayError::WrongPassword)
            }
            Ok(Err(error)) => Err(classify_sign_in(&error)),
        }
    }

    async fn sign_out(&self) -> Result<(), GatewayError> {
        let client = self.live()?.client.clone();
        call(client.sign_out()).await?;
        self.shutdown().await;
        self.session
            .erase()
            .map_err(|_| GatewayError::Unexpected("session"))
    }

    async fn list_dialogs(&self) -> Result<Vec<DialogInfo>, GatewayError> {
        let client = self.live()?.client.clone();
        guarded(async move {
            let mut dialogs = Vec::new();
            let mut iterator = client.iter_dialogs();
            while let Some(dialog) = call(iterator.next()).await? {
                dialogs.extend(dialog_info(&dialog));
            }
            Ok(dialogs)
        })
        .await
    }

    async fn resolve_username(&self, username: &str) -> Result<Option<DialogInfo>, GatewayError> {
        let client = self.live()?.client.clone();
        let username = username.to_string();
        let peer = guarded(async move { call(client.resolve_username(&username)).await }).await?;
        Ok(peer.and_then(|peer| {
            let mut info = DialogInfo::new(
                peer.id().bot_api_dialog_id()?,
                peer.name().unwrap_or_default(),
                super::DialogKind::Other,
            );
            info.username = peer.username().map(str::to_owned);
            info.kind = match &peer {
                grammers_client::peer::Peer::Group(group) => dialog_of_chat(&group.raw)
                    .map_or(super::DialogKind::Supergroup, |chat| chat.kind),
                grammers_client::peer::Peer::Channel(_) => super::DialogKind::Channel,
                grammers_client::peer::Peer::User(user) => {
                    if user.is_bot() {
                        super::DialogKind::Bot
                    } else {
                        super::DialogKind::Private
                    }
                }
                grammers_client::peer::Peer::Community(_) => super::DialogKind::Other,
            };
            Some(info)
        }))
    }

    async fn check_invite(&self, invite_hash: &str) -> Result<InviteCheck, GatewayError> {
        let client = self.live()?.client.clone();
        let request = tl::functions::messages::CheckChatInvite {
            hash: invite_hash.to_string(),
        };
        let result = match call(client.invoke(&request)).await {
            Ok(result) => result,
            Err(GatewayError::Rpc { name, .. }) if name.starts_with("INVITE_HASH") => {
                return Ok(InviteCheck::Invalid);
            }
            Err(error) => return Err(error),
        };
        Ok(match result {
            tl::enums::ChatInvite::Already(already) => {
                dialog_of_chat(&already.chat).map_or(InviteCheck::Invalid, InviteCheck::Member)
            }
            tl::enums::ChatInvite::Invite(invite) => InviteCheck::NotMember {
                title: Some(invite.title),
            },
            tl::enums::ChatInvite::Peek(peek) => {
                dialog_of_chat(&peek.chat).map_or(InviteCheck::Invalid, InviteCheck::Member)
            }
        })
    }

    async fn newest_id(&self, chat_id: i64) -> Result<i64, GatewayError> {
        let page = self.history_before(chat_id, None, 0, 1).await?;
        Ok(page.first().map_or(0, |message| message.msg_id))
    }

    async fn history_before(
        &self,
        chat_id: i64,
        before_id: Option<i64>,
        min_id: i64,
        limit: usize,
    ) -> Result<Vec<MessageRecord>, GatewayError> {
        let (client, peer) = (self.live()?.client.clone(), self.peer_ref(chat_id).await?);
        let request = tl::functions::messages::GetHistory {
            peer: peer.into(),
            offset_id: before_id.map_or(0, |id| i32::try_from(id).unwrap_or(i32::MAX)),
            offset_date: 0,
            add_offset: 0,
            limit: page_limit(limit, MAX_PAGE),
            max_id: 0,
            min_id: i32::try_from(min_id).unwrap_or(0),
            hash: 0,
        };
        let page = call(client.invoke(&request)).await?;
        let (messages, directory) = inside(page, |messages, users, chats| {
            (messages, Directory::new(&users, &chats))
        })?;
        let mut records = self.records(chat_id, &messages, &directory);
        records.retain(|record| {
            record.msg_id > min_id && before_id.is_none_or(|before| record.msg_id < before)
        });
        records.sort_by_key(|record| std::cmp::Reverse(record.msg_id));
        Ok(records)
    }

    async fn history_after(
        &self,
        chat_id: i64,
        after_id: i64,
        limit: usize,
    ) -> Result<Vec<MessageRecord>, GatewayError> {
        let (client, peer) = (self.live()?.client.clone(), self.peer_ref(chat_id).await?);
        // One more than wanted is asked for, since the page starts at the anchor message.
        let wanted = limit.clamp(1, MAX_PAGE - 1);
        let asked = page_limit(wanted + 1, MAX_PAGE);
        let after = i32::try_from(after_id).unwrap_or(i32::MAX);
        let request = tl::functions::messages::GetHistory {
            peer: peer.into(),
            offset_id: after,
            offset_date: 0,
            add_offset: -asked,
            limit: asked,
            max_id: 0,
            min_id: after,
            hash: 0,
        };
        let page = call(client.invoke(&request)).await?;
        let (messages, directory) = inside(page, |messages, users, chats| {
            (messages, Directory::new(&users, &chats))
        })?;
        let mut records = self.records(chat_id, &messages, &directory);
        records.retain(|record| record.msg_id > after_id);
        records.sort_by_key(|record| record.msg_id);
        records.truncate(wanted);
        Ok(records)
    }

    async fn messages_by_id(
        &self,
        chat_id: i64,
        ids: &[i64],
    ) -> Result<Vec<Option<MessageRecord>>, GatewayError> {
        let (client, peer) = (self.live()?.client.clone(), self.peer_ref(chat_id).await?);
        let input: Vec<tl::enums::InputMessage> = ids
            .iter()
            .map(|id| {
                tl::enums::InputMessage::Id(tl::types::InputMessageId {
                    id: i32::try_from(*id).unwrap_or(0),
                })
            })
            .collect();
        let page = if peer.id.kind() == PeerKind::Channel {
            call(client.invoke(&tl::functions::channels::GetMessages {
                channel: peer.into(),
                id: input,
            }))
            .await?
        } else {
            call(client.invoke(&tl::functions::messages::GetMessages { id: input })).await?
        };
        let (messages, directory) = inside(page, |messages, users, chats| {
            (messages, Directory::new(&users, &chats))
        })?;
        let mut by_id: HashMap<i64, MessageRecord> = HashMap::new();
        // For a basic group `messages.getMessages` is not scoped to the chat: ids are global.
        for record in self.records(chat_id, &messages, &directory) {
            if record.chat_id == chat_id {
                by_id.insert(record.msg_id, record);
            }
        }
        Ok(ids.iter().map(|id| by_id.remove(id)).collect())
    }

    async fn download_media(
        &self,
        chat_id: i64,
        msg_id: i64,
        limit_bytes: u64,
        sink: &mut dyn MediaSink,
    ) -> Result<MediaOutcome, GatewayError> {
        let (client, peer) = (self.live()?.client.clone(), self.peer_ref(chat_id).await?);
        let fetched =
            call(client.get_messages_by_id(peer, &[i32::try_from(msg_id).unwrap_or(0)])).await?;
        let Some(media) = fetched
            .into_iter()
            .flatten()
            .find_map(|message| message.media())
        else {
            return Ok(MediaOutcome::Unavailable);
        };
        download(&client, &self.session, &media, limit_bytes, sink).await
    }

    async fn next_event(&self) -> Result<ChatEvent, GatewayError> {
        let live = self.live()?;
        let existing = self.stream.borrow_mut().take();
        let mut stream = match existing {
            Some(stream) => stream,
            None => {
                let receiver = self
                    .updates_rx
                    .borrow_mut()
                    .take()
                    .ok_or(GatewayError::Library)?;
                live.client
                    .stream_updates(receiver, UpdatesConfiguration { catch_up: true })
                    .await
                    .map_err(|_| GatewayError::Network)?
            }
        };
        loop {
            let update = stream.next().await.map_err(|error| classify(&error));
            let update = match update {
                Ok(update) => update,
                Err(error) => return Err(error),
            };
            let event = match update {
                Update::NewMessage(message) => self.message_event(&message, false),
                Update::MessageEdited(message) => self.message_event(&message, true),
                Update::MessageDeleted(deletion) => Some(ChatEvent::Deleted {
                    chat_id: deletion.channel_id().map(|id| marked_id(Kind::Channel, id)),
                    msg_ids: deletion
                        .into_messages()
                        .into_iter()
                        .map(i64::from)
                        .collect(),
                }),
                _ => None,
            };
            let Some(event) = event else { continue };
            if self.clock.now().0 - self.last_save.get() >= STATE_SAVE_SECONDS {
                let _ = stream.sync_update_state().await;
                self.last_save.set(self.clock.now().0);
                let _ = self.session.harden_now();
            }
            *self.stream.borrow_mut() = Some(stream);
            return Ok(event);
        }
    }

    async fn save_update_state(&self) -> Result<(), GatewayError> {
        let stream = self.stream.borrow_mut().take();
        if let Some(stream) = stream {
            let _ = stream.sync_update_state().await;
            *self.stream.borrow_mut() = Some(stream);
        }
        self.session
            .harden_now()
            .map_err(|_| GatewayError::Unexpected("session permissions"))
    }

    fn note_username(&self, chat_id: i64, username: Option<&str>) {
        self.usernames
            .borrow_mut()
            .insert(chat_id, username.map(str::to_owned));
    }
}

/// A page size the server accepts: at least one message, at most `ceiling`.
fn page_limit(limit: usize, ceiling: usize) -> i32 {
    i32::try_from(limit.clamp(1, ceiling)).unwrap_or(i32::MAX)
}
