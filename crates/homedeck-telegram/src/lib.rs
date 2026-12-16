//! The Telegram collector (Q69, stage T5): a read-only MTProto client that archives the
//! chats of the library in ChatImport's format, through `homedeck-chats`.
//!
//! The crate reaches the network, and only with the account's own session: it never sends,
//! edits, deletes, joins or marks as read (invariant I11), and no message, name, phone
//! number or invite hash ever reaches a log or an error text. Collection is off until the
//! settings say otherwise and the person signs in.
//!
//! The front ends see a blocking facade: [`TelegramService`] and channels of
//! [`ServiceEvent`]. One OS thread runs a `current_thread` tokio runtime behind it; no
//! `grammers` type and no `Future` crosses the facade.

mod backoff;
mod clock;
pub mod credential;
mod disk_guard;
mod env;
pub mod error;
pub mod events;
mod flood;
mod gateway;
mod halt;
pub mod ids;
pub mod import;
pub mod interrupt;
mod io;
mod login;
mod media;
pub mod paths;
mod recheck;
mod registry;
mod resolution;
mod router;
mod secret;
mod service;
pub mod session;
pub mod settings;
mod slots;
pub mod status;
mod supervisor;
mod worker;

#[cfg(test)]
mod tests;

pub use clock::{Clock, SharedClock, SystemClock};
pub use error::{GatewayError, Result, TelegramError};
pub use events::{Level, LoginStep, ServiceEvent};
pub use gateway::{DialogInfo, DialogKind};
pub use login::LoginReply;
pub use resolution::{ResolveStatus, ResolvedChat};
pub use secret::SecretString;
pub use service::{
    CommandReply, ForeignWriterProbe, ProcessProbe, ServiceCommand, ServiceConfig, TelegramService,
    TrimSummary,
};
pub use settings::TelegramSettings;
pub use status::{
    BackfillKind, BackfillView, ChatStatus, DiskView, LOOKUP_FAILED, LibraryResolution, RunState,
    ServiceStatus,
};
