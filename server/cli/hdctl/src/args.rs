use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "hdctl", version, about = "The HomeDeck Server command line")]
pub(crate) struct Cli {
    /// The control API.
    #[arg(
        long,
        global = true,
        env = "CONTROL_API_URL",
        default_value = "http://localhost:8080"
    )]
    pub(crate) api: String,
    /// The agent (search, ask, hot topics).
    #[arg(
        long,
        global = true,
        env = "AGENT_URL",
        default_value = "http://localhost:8090"
    )]
    pub(crate) agent: String,
    /// The internal token. Prefer `--token-file` or the environment: an argument shows in `ps`.
    #[arg(long, global = true, env = "HDCTL_TOKEN", hide_env_values = true)]
    pub(crate) token: Option<String>,
    #[arg(long, global = true)]
    pub(crate) token_file: Option<PathBuf>,
    /// Print the raw JSON of the answer.
    #[arg(long, global = true)]
    pub(crate) json: bool,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Services, collector, queues, disk, GPU.
    Status,
    #[command(subcommand)]
    Chats(ChatsCommand),
    #[command(subcommand)]
    Telegram(TelegramCommand),
    /// Search the archive.
    Search(SearchArgs),
    /// Ask a question; the agent answers with citations.
    Ask(AskArgs),
    /// Rate an answer (the id `ask` prints): `up` or `down`; the same again withdraws it, `none`
    /// withdraws whatever there is.
    Rate {
        id: i64,
        #[arg(value_enum)]
        rating: RatingChoice,
    },
    /// Hot topics.
    Hot {
        /// `day`, `week` or `month`.
        #[arg(long, default_value = "week")]
        period: String,
    },
    #[command(subcommand)]
    Digest(DigestCommand),
    #[command(subcommand)]
    Jobs(JobsCommand),
    /// Rebuild the index from the archive.
    Reindex {
        #[arg(long)]
        chat: Option<String>,
        /// A date (2026-12-01) or an RFC 3339 instant.
        #[arg(long)]
        from: Option<String>,
    },
    #[command(subcommand)]
    Backup(BackupCommand),
    /// Remove the system's data or chosen parts of it. Irreversible: shows a plan first.
    Cleanup(CleanupArgs),
    /// The storage parts: which disks hold the archive, backups and exports.
    #[command(subcommand)]
    Storage(StorageCommand),
    /// Today's model use against the daily token limits, and the state of the free model chain.
    Spending,
    /// Write the digests, the answers rated up and the kept reports as Markdown notes into
    /// `exports/obsidian/`, a folder Obsidian opens. Safe to repeat: the same notes are rewritten.
    Export,
    /// Check this machine and the stack: Docker, secrets, model files, disk, ports, the services,
    /// the clock. Says what to fix; exits 1 when something is a problem.
    Doctor(DoctorArgs),
    /// Prove the system works after an update: an invented chat is written, indexed, searched
    /// in three languages and put to the agent, then removed. Run it on the host.
    Check(CheckArgs),
    /// Print the system's morning or weekly report of itself.
    Report {
        #[arg(value_enum)]
        kind: ReportChoice,
        /// Build it now instead of reading the stored one.
        #[arg(long)]
        fresh: bool,
    },
}

#[derive(Debug, Args)]
pub(crate) struct DoctorArgs {
    /// The folder with `compose.yaml` and `.env`; found by walking up from here when omitted.
    #[arg(long)]
    pub(crate) deploy_dir: Option<PathBuf>,
    /// Also make one tiny call per model alias through LiteLLM (a few tokens of each provider).
    #[arg(long)]
    pub(crate) models: bool,
}

#[derive(Debug, Args)]
pub(crate) struct CheckArgs {
    /// The folder with `compose.yaml` and `.env`; found by walking up from here when omitted.
    #[arg(long)]
    pub(crate) deploy_dir: Option<PathBuf>,
    /// The longest wait for the index to show the chat, in seconds.
    #[arg(long, default_value_t = 120)]
    pub(crate) wait: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum RatingChoice {
    Up,
    Down,
    #[value(name = "none")]
    Withdraw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum ReportChoice {
    Morning,
    Weekly,
}

#[derive(Debug, Subcommand)]
pub(crate) enum ChatsCommand {
    List,
    Add {
        /// `@name`, `https://t.me/name`, an invitation link or a numeric id.
        reference: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, value_delimiter = ',')]
        tags: Vec<String>,
        /// Default: true for an invitation link, false otherwise.
        #[arg(long, num_args = 0..=1, default_missing_value = "true")]
        local_only: Option<bool>,
    },
    Remove {
        reference: String,
        /// Do not ask.
        #[arg(long, short)]
        yes: bool,
    },
    /// Without a reference, pauses the whole collector.
    Pause {
        reference: Option<String>,
    },
    Resume {
        reference: Option<String>,
    },
    /// `key=value` pairs: local_only, tags, lang_hint, enabled, name.
    Set {
        reference: String,
        #[arg(required = true, value_name = "KEY=VALUE")]
        assignments: Vec<String>,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum TelegramCommand {
    /// Sign in: phone, code, then the 2FA password if the account has one.
    Login,
    Logout {
        #[arg(long, short)]
        yes: bool,
    },
    Dialogs,
}

#[derive(Debug, Args)]
pub(crate) struct SearchArgs {
    pub(crate) query: String,
    /// Words such as `last week` or `прошлая неделя`.
    #[arg(long)]
    pub(crate) period: Option<String>,
    #[arg(long)]
    pub(crate) chat: Option<String>,
    #[arg(long, default_value_t = 10)]
    pub(crate) limit: u32,
}

#[derive(Debug, Args)]
pub(crate) struct AskArgs {
    pub(crate) question: String,
    #[arg(long)]
    pub(crate) period: Option<String>,
    #[arg(long)]
    pub(crate) chat: Option<String>,
}

#[derive(Debug, Subcommand)]
pub(crate) enum DigestCommand {
    Create {
        #[arg(long)]
        period: Option<String>,
        #[arg(long)]
        target: Option<String>,
    },
    List {
        /// building, draft, approved, published, rejected or failed.
        #[arg(long)]
        status: Option<String>,
    },
    Show {
        id: i64,
    },
    Approve {
        id: i64,
    },
    Publish {
        id: i64,
    },
    Reject {
        id: i64,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum JobsCommand {
    List,
    Run { name: String },
}

#[derive(Debug, Subcommand)]
pub(crate) enum BackupCommand {
    /// Back up Postgres into volumes now, then archive the logs.
    Now,
    /// The backups on disk, the newest first.
    List,
    /// Restore a backup into a throwaway database and compare it with its manifest.
    Check {
        /// The backup's id (see `backup list`); the newest when omitted.
        id: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum StorageCommand {
    /// The parts, what each holds and whether its disk is there.
    List,
    /// Write to another part from now on (backups and exports at once, the archive after a copy).
    Switch(StorageSwitchArgs),
    /// Write one ordinary archive out of every part into a new folder. Never changes the parts.
    Join(StorageJoinArgs),
}

#[derive(Debug, Args)]
pub(crate) struct StorageSwitchArgs {
    /// The part's number (see `storage list`).
    pub(crate) number: u32,
    /// Only these: `archive`, `backups`, `exports` (default: all three).
    #[arg(long, value_delimiter = ',')]
    pub(crate) only: Vec<String>,
    /// Skip the question.
    #[arg(long, short)]
    pub(crate) yes: bool,
}

#[derive(Debug, Args)]
pub(crate) struct StorageJoinArgs {
    /// The new folder, which must not exist or be empty.
    #[arg(long)]
    pub(crate) to: std::path::PathBuf,
    /// Go on although a part is not online: its months are then missing from the result.
    #[arg(long)]
    pub(crate) allow_missing: bool,
}

#[derive(Debug, Args)]
pub(crate) struct CleanupArgs {
    /// Empty the database (the library of chats, settings, schedules and the audit log stay).
    #[arg(long)]
    pub(crate) database: bool,
    /// Remove the log archives.
    #[arg(long)]
    pub(crate) logs: bool,
    /// Remove the database backups.
    #[arg(long)]
    pub(crate) backups: bool,
    /// Remove the collected Telegram archive.
    #[arg(long)]
    pub(crate) archive: bool,
    /// Remove the exports.
    #[arg(long)]
    pub(crate) exports: bool,
    /// Everything above; asks for the phrase to be typed.
    #[arg(long)]
    pub(crate) all: bool,
    /// Skip the question. The phrase for `--all` is still typed.
    #[arg(long, short)]
    pub(crate) yes: bool,
}

#[cfg(test)]
mod tests;
