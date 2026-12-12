use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

#[derive(Debug, Args)]
pub(crate) struct KnowledgeArgs {
    #[command(subcommand)]
    pub command: KnowledgeCommand,
}

#[derive(Debug, Subcommand)]
pub(crate) enum KnowledgeCommand {
    /// Search the messages of the archive.
    ///
    /// Words must all be present; "a phrase" is exact; -word excludes; OR offers a choice.
    /// Filters: chat: from: since: until: on: period: has: is: len:
    Search(KnowledgeSearchArgs),
    /// Show a message with the messages around it.
    Context(KnowledgeContextArgs),
    /// Build the search index again from the archive.
    Reindex(ArchiveArgs),
}

#[derive(Debug, Args)]
pub(crate) struct ArchiveArgs {
    /// The archive folder. Default: the one the application is set to read, else ChatImport on the Desktop.
    #[arg(long, value_name = "DIR")]
    pub archive: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum SortArg {
    Newest,
    Oldest,
    Relevance,
}

#[derive(Debug, Args)]
pub(crate) struct KnowledgeSearchArgs {
    /// What to look for, in quotes: 'bank account -wine'.
    #[arg(allow_hyphen_values = true)]
    pub query: String,

    /// Only this period: 7d, "last week", 2026-11, 2026-11-01..2026-11-10.
    #[arg(long)]
    pub period: Option<String>,

    /// Only this chat: its title, @username, link, folder name or id.
    #[arg(long, allow_hyphen_values = true)]
    pub chat: Option<String>,

    #[arg(long, value_enum, default_value_t = SortArg::Newest)]
    pub sort: SortArg,

    /// How many messages to show, 1 to 100.
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=100))]
    pub limit: u32,

    /// How many matches to skip first.
    #[arg(long, default_value_t = 0)]
    pub offset: u32,

    /// The time zone of dates in the query, such as America/Montevideo. Default: this
    /// computer's.
    #[arg(long, value_name = "NAME")]
    pub zone: Option<String>,

    #[command(flatten)]
    pub archive: ArchiveArgs,
}

#[derive(Debug, Args)]
pub(crate) struct KnowledgeContextArgs {
    /// The chat: its title, @username, link, folder name or id.
    #[arg(allow_hyphen_values = true)]
    pub chat: String,

    pub msg_id: i64,

    /// Messages before it, up to 100.
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u32).range(0..=100))]
    pub before: u32,

    /// Messages after it, up to 100.
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u32).range(0..=100))]
    pub after: u32,

    #[command(flatten)]
    pub archive: ArchiveArgs,
}
