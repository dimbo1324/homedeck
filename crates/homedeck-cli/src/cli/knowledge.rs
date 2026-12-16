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
    /// Knowledge packs: a slice of the archive to keep apart, carry away and search on its own.
    Packs(PacksArgs),
    /// Your notes: conclusions saved with the messages they stand on.
    Notes(NotesArgs),
}

#[derive(Debug, Args)]
pub(crate) struct PacksArgs {
    #[command(subcommand)]
    pub command: PacksCommand,
}

#[derive(Debug, Subcommand)]
pub(crate) enum PacksCommand {
    /// The packs beside the archive and the ones mounted.
    List(ArchiveArgs),
    /// Copy whole months of some chats into a new pack. The archive is not changed.
    Create(PacksCreateArgs),
    /// Move the months before one out of the archive into a pack and raise the floor, so they
    /// are not fetched again. Shows what it would do until --yes.
    MoveOut(PacksMoveOutArgs),
    /// Write a pack as a .zip or .7z file.
    Export(PacksExportArgs),
    /// Unpack an exported pack beside the archive, after checking it.
    Import(PacksImportArgs),
    /// Check every file of a pack against its checksums.
    Verify(PacksIdArgs),
    /// Search a pack together with the archive.
    Mount(PacksMountArgs),
    /// Stop searching a pack and forget its index. Its files stay.
    Unmount(PacksIdArgs),
    /// Put the messages of a pack back into the archive. Messages the archive has keep its version.
    MergeBack(PacksIdArgs),
    /// Delete a pack's folder. Shows what it would do until --yes.
    Remove(PacksRemoveArgs),
}

#[derive(Debug, Args)]
pub(crate) struct PacksIdArgs {
    /// The pack's id, as `packs list` shows it.
    pub id: String,

    #[command(flatten)]
    pub archive: ArchiveArgs,
}

#[derive(Debug, Args)]
pub(crate) struct PacksCreateArgs {
    /// What the pack is called.
    #[arg(long)]
    pub title: String,

    /// Only this chat (repeat for several): its title, @username, link, folder name or id.
    #[arg(long, allow_hyphen_values = true)]
    pub chat: Vec<String>,

    /// The first month, 2026-01.
    #[arg(long, value_name = "YYYY-MM")]
    pub since: Option<String>,

    /// The last month, included.
    #[arg(long, value_name = "YYYY-MM")]
    pub until: Option<String>,

    #[command(flatten)]
    pub archive: ArchiveArgs,
}

#[derive(Debug, Args)]
pub(crate) struct PacksMoveOutArgs {
    /// What the pack is called.
    #[arg(long)]
    pub title: String,

    /// Every month before this one moves out, 2026-11.
    #[arg(long, value_name = "YYYY-MM")]
    pub before: String,

    /// Only this chat (repeat for several).
    #[arg(long, allow_hyphen_values = true)]
    pub chat: Vec<String>,

    /// Do it. Without it nothing changes.
    #[arg(long)]
    pub yes: bool,

    #[command(flatten)]
    pub archive: ArchiveArgs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum PackFormatArg {
    Zip,
    #[value(name = "7z")]
    SevenZip,
}

#[derive(Debug, Args)]
pub(crate) struct PacksExportArgs {
    pub id: String,

    /// The file to write, ending in .zip or .7z.
    #[arg(long, value_name = "FILE")]
    pub out: PathBuf,

    #[arg(long, value_enum, default_value_t = PackFormatArg::Zip)]
    pub format: PackFormatArg,

    /// After the file is written and read back, delete the pack's folder. Shows what it would
    /// do until --yes.
    #[arg(long)]
    pub remove: bool,

    #[arg(long)]
    pub yes: bool,

    #[command(flatten)]
    pub archive: ArchiveArgs,
}

#[derive(Debug, Args)]
pub(crate) struct PacksImportArgs {
    /// The exported file.
    pub file: PathBuf,

    /// Mount the pack after it is imported.
    #[arg(long)]
    pub mount: bool,

    #[command(flatten)]
    pub archive: ArchiveArgs,
}

#[derive(Debug, Args)]
pub(crate) struct PacksMountArgs {
    pub id: String,

    /// The pack's folder, when it is not beside the archive (a flash drive).
    #[arg(long, value_name = "DIR")]
    pub path: Option<PathBuf>,

    #[command(flatten)]
    pub archive: ArchiveArgs,
}

#[derive(Debug, Args)]
pub(crate) struct PacksRemoveArgs {
    pub id: String,

    #[arg(long)]
    pub yes: bool,

    #[command(flatten)]
    pub archive: ArchiveArgs,
}

#[derive(Debug, Args)]
pub(crate) struct NotesArgs {
    #[command(subcommand)]
    pub command: NotesCommand,
}

#[derive(Debug, Subcommand)]
pub(crate) enum NotesCommand {
    /// The newest notes first.
    List(NotesListArgs),
    /// One note with its text and the messages it cites.
    Show(NoteIdArgs),
    /// Notes that hold every word of the query. A note past its validity is marked outdated.
    Search(NotesSearchArgs),
    /// Save a note.
    Create(NotesCreateArgs),
    /// Delete a note. Shows what it would do until --yes.
    Delete(NotesDeleteArgs),
}

#[derive(Debug, Args)]
pub(crate) struct NoteIdArgs {
    pub id: String,
}

#[derive(Debug, Args)]
pub(crate) struct NotesListArgs {
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u32).range(1..=100))]
    pub limit: u32,

    #[arg(long, default_value_t = 0)]
    pub offset: u32,
}

#[derive(Debug, Args)]
pub(crate) struct NotesSearchArgs {
    #[arg(allow_hyphen_values = true)]
    pub query: String,

    /// Only notes with this tag (repeat for several).
    #[arg(long)]
    pub tag: Vec<String>,

    /// Leave out notes past their validity.
    #[arg(long)]
    pub current_only: bool,

    #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..=20))]
    pub limit: u32,
}

#[derive(Debug, Args)]
pub(crate) struct NotesCreateArgs {
    #[arg(long)]
    pub title: String,

    #[arg(long)]
    pub body: String,

    #[arg(long)]
    pub tag: Vec<String>,

    /// A message the note stands on, as c:<chat_id>:<msg_id> (repeat).
    #[arg(long, value_name = "REF")]
    pub source: Vec<String>,

    /// The note holds from this date, 2026-10-01 (UTC).
    #[arg(long, value_name = "DATE")]
    pub valid_from: Option<String>,

    /// The note holds until the end of this date (UTC).
    #[arg(long, value_name = "DATE")]
    pub valid_to: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct NotesDeleteArgs {
    pub id: String,

    #[arg(long)]
    pub yes: bool,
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
