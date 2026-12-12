//! The seam between the collector's logic and the Telegram client library. Workers,
//! rechecks and the router know only this trait; tests put a scripted gateway behind it.
//! Chats are named by their marked id (`-100…` for channels).

use homedeck_chats::MessageRecord;

use crate::error::GatewayError;
use crate::secret::SecretString;

mod download;
pub(crate) mod errors;
pub(crate) mod grammers;
pub(crate) mod mapper;
pub(crate) mod raw_view;

pub(crate) const MAX_PAGE: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogKind {
    BasicGroup,
    Supergroup,
    Channel,
    Private,
    Bot,
    Other,
}

impl DialogKind {
    /// A group or a channel: the only things the collector reads.
    pub fn is_chat(self) -> bool {
        matches!(self, Self::BasicGroup | Self::Supergroup | Self::Channel)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::BasicGroup => "group",
            Self::Supergroup => "supergroup",
            Self::Channel => "channel",
            Self::Private => "private",
            Self::Bot => "bot",
            Self::Other => "other",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogInfo {
    pub chat_id: i64,
    pub title: String,
    pub username: Option<String>,
    pub kind: DialogKind,
    pub forum: bool,
    pub left: bool,
    pub deactivated: bool,
    pub migrated_to: Option<i64>,
}

impl DialogInfo {
    pub fn new(chat_id: i64, title: &str, kind: DialogKind) -> Self {
        Self {
            chat_id,
            title: title.to_string(),
            username: None,
            kind,
            forum: false,
            left: false,
            deactivated: false,
            migrated_to: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InviteCheck {
    Invalid,
    Member(DialogInfo),
    NotMember { title: Option<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SignInOutcome {
    Authorized,
    PasswordRequired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChatEvent {
    New(MessageRecord),
    Edited(MessageRecord),
    /// `chat_id` is `None` for a basic group or a private chat: Telegram names only the ids.
    Deleted {
        chat_id: Option<i64>,
        msg_ids: Vec<i64>,
    },
    /// Updates may have been lost (a gap, a full channel): everything must be caught up.
    Gap,
}

/// Where a download goes. A write that fails stops the download.
pub(crate) trait MediaSink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MediaOutcome {
    /// The message or its file is gone, or it has no downloadable file.
    Unavailable,
    /// The file is, or became while downloading, larger than the limit.
    TooLarge,
    Completed {
        bytes: u64,
    },
}

/// Read-only by construction: nothing here sends, edits, deletes, joins or marks as read.
#[allow(async_fn_in_trait)] // the collector never leaves its one thread, so no `Send` is needed
pub(crate) trait TelegramGateway {
    async fn connect(&self) -> Result<(), GatewayError>;
    /// Rebuilds the connection after the library failed; the session is kept.
    async fn reconnect(&self) -> Result<(), GatewayError>;
    async fn shutdown(&self);
    async fn is_authorized(&self) -> Result<bool, GatewayError>;
    async fn request_login_code(&self, phone: &str) -> Result<(), GatewayError>;
    async fn sign_in(&self, code: &str) -> Result<SignInOutcome, GatewayError>;
    async fn check_password(&self, password: &SecretString) -> Result<(), GatewayError>;
    /// Ends the session on Telegram's side and deletes the local one.
    async fn sign_out(&self) -> Result<(), GatewayError>;

    async fn list_dialogs(&self) -> Result<Vec<DialogInfo>, GatewayError>;
    /// Expensive and quickly followed by long flood waits: callers cache the answer.
    async fn resolve_username(&self, username: &str) -> Result<Option<DialogInfo>, GatewayError>;
    async fn check_invite(&self, invite_hash: &str) -> Result<InviteCheck, GatewayError>;

    /// The id of the newest message, 0 for an empty chat.
    async fn newest_id(&self, chat_id: i64) -> Result<i64, GatewayError>;
    /// Newest first: `min_id < id < before_id` (`None` = from the newest), at most `limit`.
    async fn history_before(
        &self,
        chat_id: i64,
        before_id: Option<i64>,
        min_id: i64,
        limit: usize,
    ) -> Result<Vec<MessageRecord>, GatewayError>;
    /// Oldest first: `id > after_id`, at most `limit`.
    async fn history_after(
        &self,
        chat_id: i64,
        after_id: i64,
        limit: usize,
    ) -> Result<Vec<MessageRecord>, GatewayError>;
    /// One entry per asked id; a missing id (an empty message on the wire) is `None`.
    async fn messages_by_id(
        &self,
        chat_id: i64,
        ids: &[i64],
    ) -> Result<Vec<Option<MessageRecord>>, GatewayError>;
    /// The implementation stops once `limit_bytes` is exceeded; the caller's sink counts too.
    async fn download_media(
        &self,
        chat_id: i64,
        msg_id: i64,
        limit_bytes: u64,
        sink: &mut dyn MediaSink,
    ) -> Result<MediaOutcome, GatewayError>;

    /// The next live event; waits. An error ends the stream until `reconnect`.
    async fn next_event(&self) -> Result<ChatEvent, GatewayError>;
    /// The library saves its update state only when asked.
    async fn save_update_state(&self) -> Result<(), GatewayError>;
    /// The public name of a chat, for the `link` of its messages.
    fn note_username(&self, _chat_id: i64, _username: Option<&str>) {}
}
