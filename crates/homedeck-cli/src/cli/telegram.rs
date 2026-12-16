//! `homedeck telegram`: the collector from the command line — signing in, the library,
//! collecting in a console, and the maintenance of the archive (Q69, stage T5).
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
    /// Collect in this console until Ctrl-C.
    Run(TelegramRunArgs),
    /// Compare the recent days with Telegram and record edits and deletions.
    Recheck(TelegramRecheckArgs),
    /// Delete the oldest share of the stored history. Without --yes only shows what would go.
    Trim(TelegramTrimArgs),
    /// Fetch older history than the current floor.
    Backfill(TelegramBackfillArgs),
    /// Compare the parts, state.json and the media of every chat.
    Check(TelegramCheckArgs),
    /// Write one chat as a JSON array.
    ExportJson(TelegramExportArgs),
    /// Take over the settings of the Python ChatImport. Without --yes only shows the preview.
    ImportChatimport(TelegramImportArgs),
}

#[derive(Debug, Args)]
pub(crate) struct TelegramRunArgs {
    /// Catch up every chat, then stop.
    #[arg(long)]
    pub once: bool,

    /// Collect only this chat: its name in the library, @username, link, numeric id or title.
    #[arg(long, value_name = "CHAT", allow_hyphen_values = true)]
    pub chat: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct TelegramRecheckArgs {
    /// Recheck only this chat.
    #[arg(long, value_name = "CHAT", allow_hyphen_values = true)]
    pub chat: Option<String>,

    /// How many recent days to compare. Default: the setting.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    pub days: Option<u32>,
}

#[derive(Debug, Args)]
pub(crate) struct TelegramTrimArgs {
    /// The share of the oldest history: 25, 50 or 75.
    #[arg(value_parser = ["25", "50", "75"])]
    pub percent: String,

    /// Trim only this chat.
    #[arg(long, value_name = "CHAT", allow_hyphen_values = true)]
    pub chat: Option<String>,

    /// Delete. Without it nothing changes.
    #[arg(long)]
    pub yes: bool,
}

#[derive(Debug, Args)]
pub(crate) struct TelegramBackfillArgs {
    /// Lower the history floor, so the next run fetches older messages.
    #[arg(long, required = true)]
    pub deeper: bool,

    /// Only this chat.
    #[arg(long, value_name = "CHAT", allow_hyphen_values = true)]
    pub chat: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct TelegramCheckArgs {
    /// Fix what can be fixed: rebuild state.json from the parts, finish a month rewrite.
    #[arg(long)]
    pub repair: bool,
}

#[derive(Debug, Args)]
pub(crate) struct TelegramExportArgs {
    /// The chat: its name in the library, @username, link, numeric id or title.
    #[arg(long, value_name = "CHAT", allow_hyphen_values = true)]
    pub chat: String,

    /// The file to write. Default: `_exports/<chat folder>.json` in the archive.
    #[arg(long, value_name = "FILE")]
    pub out: Option<PathBuf>,

    /// Keep sender names (personal data). Left out by default.
    #[arg(long)]
    pub names: bool,
}

#[derive(Debug, Args)]
pub(crate) struct TelegramImportArgs {
    /// ChatImport's data folder. Default: where ChatImport keeps it on this system.
    #[arg(long, value_name = "DIR")]
    pub config_dir: Option<PathBuf>,

    /// Write the settings. Without it only the preview is shown.
    #[arg(long)]
    pub yes: bool,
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
