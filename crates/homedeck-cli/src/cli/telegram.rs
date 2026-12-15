//! `homedeck telegram`: the collector from the command line, for the jobs that do not need
//! the window — signing in, listing the account's groups and channels, and editing the
//! library of chats to collect. `run` and the maintenance commands stay in the application
//! for now; the desktop is the collector's front end (Q69, stage T5).
//!
//! Nothing that carries a secret is an argument: the phone number, the code and the
//! password arrive on stdin, for the reason `homedeck key set` does the same.

use std::path::PathBuf;

use clap::{Args, Subcommand};

#[derive(Debug, Args)]
pub(crate) struct TelegramArgs {
    /// The archive folder. Default: the one the application is set to collect into, else
    /// ChatImport's folder on the Desktop. The demo archive is never collected into.
    #[arg(long, global = true, value_name = "DIR")]
    pub archive: Option<PathBuf>,

    #[command(subcommand)]
    pub command: TelegramCommand,
}

#[derive(Debug, Subcommand)]
pub(crate) enum TelegramCommand {
    /// Sign in to the account. The phone number, the code and the password come from stdin.
    Login,
    /// Sign out: end the session on Telegram's side and delete it here.
    Logout,
    /// List the account's groups and channels.
    Dialogs,
    /// Read or edit the library of chats to collect.
    Library(TelegramLibraryArgs),
    /// Report the collector's settings and whether the account is signed in. Reads only.
    Status,
}

#[derive(Debug, Args)]
pub(crate) struct TelegramLibraryArgs {
    #[command(subcommand)]
    pub command: TelegramLibraryCommand,
}

#[derive(Debug, Subcommand)]
pub(crate) enum TelegramLibraryCommand {
    /// List the chats, in file order.
    List,
    /// Add a chat by reference: a link, @name, numeric id or title.
    Add(TelegramLibraryAddArgs),
    /// Collect a chat that was switched off.
    Enable(TelegramLibraryChatArgs),
    /// Stop collecting a chat. What is already on disk stays.
    Disable(TelegramLibraryChatArgs),
    /// Remove a chat from the library. Its archive stays on disk.
    Remove(TelegramLibraryChatArgs),
}

#[derive(Debug, Args)]
pub(crate) struct TelegramLibraryAddArgs {
    /// A link, @name, numeric id or title.
    #[arg(allow_hyphen_values = true)]
    pub reference: String,

    /// A name to show instead of the reference.
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct TelegramLibraryChatArgs {
    /// The chat: its name in the library, @username, link, numeric id or title.
    #[arg(allow_hyphen_values = true)]
    pub chat: String,
}
