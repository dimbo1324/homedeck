//! The command surface, exactly as `docs/__arch__/ROADMAP.md` §3 specifies it for stage S10:
//! `export`, `preview`, `scan`, `history`, `doctor`, with `--preset`, `--profile`,
//! `--safe-mode`, `--diff`, `--budget`, `--out` and `--json`.
//!
//! `--json` is declared once, globally, rather than repeated per command: it changes
//! how output is rendered, not what a command does, and a user should not have to
//! remember which subcommands support it.

mod assistant;
mod knowledge;
mod onefile;
mod scan;
mod telegram;
#[cfg(test)]
mod tests;
mod transcribe;
mod values;

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

pub(crate) use assistant::{AssistantArgs, AssistantAskArgs, AssistantCommand};
pub(crate) use knowledge::{
    ArchiveArgs, KnowledgeArgs, KnowledgeCommand, KnowledgeContextArgs, KnowledgeSearchArgs,
    NoteIdArgs, NotesArgs, NotesCommand, NotesCreateArgs, NotesDeleteArgs, NotesListArgs,
    NotesSearchArgs, PackFormatArg, PacksArgs, PacksCommand, PacksCreateArgs, PacksExportArgs,
    PacksIdArgs, PacksImportArgs, PacksMountArgs, PacksMoveOutArgs, PacksRemoveArgs, SortArg,
};
pub(crate) use onefile::{ChangedScope, OnefileArgs, OnefileFormat, OnefilePaths};
pub(crate) use scan::{ScanArgs, SeverityArg};
pub(crate) use telegram::{
    TelegramArgs, TelegramBackfillArgs, TelegramCheckArgs, TelegramCommand, TelegramExportArgs,
    TelegramImportArgs, TelegramLibraryAddArgs, TelegramLibraryArgs, TelegramLibraryChatArgs,
    TelegramLibraryCommand, TelegramRecheckArgs, TelegramRunArgs, TelegramTrimArgs,
};
pub(crate) use transcribe::{
    DocumentLanguageArg, SpeechDetectionArg, TranscribeArgs, TranscribeCommand, TranscribeFormat,
    TranscribeRollbackArgs, TranscribeRunArgs, TranscribeToolsArgs, TranscribeUpdatesArgs,
};
pub(crate) use values::{ArchiveFormat, DiffMode, SafeMode};

#[derive(Debug, Parser)]
#[command(
    name = "homedeck",
    version,
    about = "Turn a source folder into a clean, safe snapshot.",
    long_about = "Turn a source folder into a clean, safe snapshot: an archive plus \
                  reports fit to hand to an AI assistant and to a human.\n\n\
                  Analysis is entirely local; nothing is ever sent anywhere.\n\n\
                  Exit codes: 0 success, 1 error, 2 bad arguments, 3 critical secrets found, \
                  4 the Telegram archive is in use by another homedeck process."
)]
pub(crate) struct Cli {
    /// Emit machine-readable JSON on stdout instead of a human report.
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Run the full export pipeline and write a bundle.
    Export(ExportArgs),
    /// Report what an export would include, without writing anything.
    Preview(PreviewArgs),
    /// Scan a project for secrets and risky code.
    Scan(ScanArgs),
    /// List previous export runs.
    History(HistoryArgs),
    /// Check the environment and report what is available.
    Doctor(DoctorArgs),
    /// Strip comments (tree-sitter) and reformat with a `PATH` tool into a separate
    /// destination folder. A standalone action, not part of `export`'s pipeline.
    Sanitize(SanitizeArgs),
    /// Write the whole project's readable source into one Markdown or text file.
    Onefile(OnefileArgs),
    /// Print a shell completion script to stdout.
    Completions(CompletionsArgs),
    /// Print a roff man page to stdout.
    ///
    /// Hidden: this exists for the packaging step (audit 2026-09-07, L-1/L-10) to
    /// capture into `usr/share/man/man1/homedeck.1.gz`, not for a person to type —
    /// `man homedeck` is how the result is meant to be read, once installed.
    #[command(hide = true)]
    Manpage,
    /// Re-scan an already-produced bundle and report what is actually inside it.
    Verify(VerifyArgs),
    /// Explain why one file would, or would not, end up in the export.
    Explain(ExplainArgs),
    /// Prepare an already-exported bundle for a coding agent running on this machine.
    Handoff(HandoffArgs),
    /// Ask a provider about an already-exported bundle. **The only command that uses
    /// the network**, and only with the integration switched on in settings.
    Ask(AskArgs),
    /// Store, check or remove the API key in this machine's credential store.
    Key(KeyArgs),
    /// Set this project up to use homedeck: install the pre-commit hook.
    Init(InitArgs),
    /// Move this machine's settings to or from a file, so a team can share one
    /// configuration and produce comparable bundles.
    Settings(SettingsArgs),
    /// Record this computer's hardware, settings, software and data before reinstalling
    /// or moving to a new one, with backups of what can be restored. Local and read-only.
    Inventory(InventoryArgs),
    /// Transcribe recordings (MP3, MP4, M4A, WAV, MKV) into Markdown, text, PDF and JSON
    /// through the CrispASR engine on this machine; keep the engine and models current.
    Transcribe(TranscribeArgs),
    /// Search the local archive of Telegram chats. Local only.
    Knowledge(KnowledgeArgs),
    /// Ask a model about the Telegram archive, through the search tools. The `demo` profile
    /// needs no key and no network; a cloud profile sends found fragments, names left out and
    /// secrets masked, and only with the integration switched on.
    Assistant(AssistantArgs),
    /// The Telegram collector: sign in, the library of chats, collecting in this console,
    /// and the archive's upkeep. Connects only for login, logout, dialogs, run and recheck.
    Telegram(TelegramArgs),
    /// Serve the Model Context Protocol over stdin/stdout, so a coding agent can ask
    /// these questions itself. Speaks JSON-RPC on stdout; nothing else may go there.
    Mcp,
}

#[derive(Debug, Args)]
pub(crate) struct SettingsArgs {
    #[command(subcommand)]
    pub command: SettingsCommand,
}

#[derive(Debug, Subcommand)]
pub(crate) enum SettingsCommand {
    /// Write this machine's settings to a file others can import.
    Export(SettingsExportArgs),
    /// Replace this machine's settings with the contents of a file.
    Import(SettingsImportArgs),
}

#[derive(Debug, Args)]
pub(crate) struct SettingsExportArgs {
    /// Where to write the settings file.
    pub path: PathBuf,

    /// Overwrite the file if it already exists.
    ///
    /// Required rather than implied, for the reason `init --hook` requires it: a
    /// configuration somebody has edited is worth as much as a hook somebody has edited,
    /// and a command that replaces one without being asked is a command people stop
    /// trusting.
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub(crate) struct SettingsImportArgs {
    /// The settings file to read. A missing or malformed file is an error, not a
    /// fallback to defaults: you named this file on purpose.
    pub path: PathBuf,
}

#[derive(Debug, Args)]
pub(crate) struct HandoffArgs {
    /// The bundle to hand over: a `.zip`, `.7z` or `.rar`, an archive-set directory, or
    /// an extracted folder. Which one it is gets decided by looking at it, not by a flag.
    pub bundle: PathBuf,

    /// Which agent the handoff file is addressed to.
    #[arg(long, value_name = "ID")]
    pub agent: Option<String>,

    /// What the agent should do with the project. Falls back to the stored question,
    /// then to a general-purpose one.
    #[arg(long, value_name = "TEXT")]
    pub question: Option<String>,
}

#[derive(Debug, Args)]
pub(crate) struct AskArgs {
    /// The bundle to ask about: a `.zip`, `.7z` or `.rar`, an archive-set directory, or
    /// an extracted folder. Which one it is gets decided by looking at it, not by a flag.
    pub bundle: PathBuf,

    /// What to ask. Falls back to the stored question, then to a general-purpose one.
    #[arg(long, short = 'q', value_name = "TEXT")]
    pub question: Option<String>,

    /// The model to ask, exactly as the provider spells it. Falls back to the stored
    /// model, then to the most capable one this build knows about.
    #[arg(long, value_name = "ID")]
    pub model: Option<String>,

    /// Which provider to send to. Falls back to the configured one.
    #[arg(long, value_name = "ID")]
    pub provider: Option<String>,

    /// Describe what a send would include and stop. Nothing leaves the machine, no key
    /// is read, and the integration does not even have to be switched on.
    #[arg(long)]
    pub dry_run: bool,

    /// Send even though the bundle carries critical security findings.
    ///
    /// A separate flag rather than a prompt, and never implied: the refusal exists
    /// because sending a bundle this product has already flagged would make the scanner
    /// decorative. Overriding it is a decision somebody types out.
    #[arg(long)]
    pub override_critical: bool,
}

#[derive(Debug, Args)]
pub(crate) struct KeyArgs {
    #[command(subcommand)]
    pub command: KeyCommand,

    /// Which provider the key belongs to. Falls back to the configured one.
    #[arg(long, value_name = "ID", global = true)]
    pub provider: Option<String>,

    /// An assistant profile (see `homedeck assistant profiles`) instead of a provider: the
    /// key of a profile has an entry of its own.
    #[arg(long, value_name = "ID", global = true, conflicts_with = "provider")]
    pub profile: Option<String>,
}

#[derive(Debug, Subcommand)]
pub(crate) enum KeyCommand {
    /// Read a key from stdin and put it in the OS credential store.
    ///
    /// Stdin, never a flag: an argument is visible in `ps` and lands in shell history,
    /// and a credential that reaches either has leaked.
    Set,
    /// Say whether a key is stored. Never prints the key.
    Status,
    /// Remove the stored key.
    Clear,
}

#[derive(Debug, Args)]
pub(crate) struct InitArgs {
    /// Install the pre-commit hook that runs `homedeck scan --staged`.
    ///
    /// Required rather than implied: `init` will grow other setup steps, and a command
    /// that silently writes into `.git/` because it was run bare is a command people
    /// stop trusting.
    #[arg(long)]
    pub hook: bool,

    /// Refuse a commit the hook cannot check, instead of warning and allowing it.
    ///
    /// Without this, a colleague who has never installed homedeck still commits; the
    /// hook says loudly that nothing was checked. With it, that commit is refused. Which
    /// is right depends on whether everyone who commits here is expected to have the
    /// tool, and only the person installing the hook can say.
    #[arg(long)]
    pub strict: bool,

    /// Replace an existing hook that homedeck did not write.
    #[arg(long)]
    pub force: bool,

    #[command(flatten)]
    pub project: ProjectArgs,
}

#[derive(Debug, Args)]
pub(crate) struct ExplainArgs {
    /// The file to explain. Absolute, relative to the project, or spelled the way the
    /// export plan stores it — all three name the same file.
    pub file: PathBuf,

    #[command(flatten)]
    pub project: ProjectArgs,
}

#[derive(Debug, Args)]
pub(crate) struct VerifyArgs {
    /// The bundle to check: a `.zip`, `.7z` or `.rar`, an archive-set directory, or an
    /// extracted folder. Which one it is gets decided by looking at it, not by a flag.
    /// Reading a `.rar` needs an installed RAR tool.
    pub bundle: PathBuf,

    /// Project whose `.homedeck-allow` should be honoured while checking.
    ///
    /// Not inferred from the bundle: the bundle came from somewhere else, and letting a
    /// received archive carry its own suppression list would let a sender decide what
    /// the recipient is allowed to be told.
    #[arg(long, value_name = "DIR")]
    pub allowlist_root: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub(crate) struct CompletionsArgs {
    /// Which shell to generate a completion script for.
    #[arg(value_enum)]
    pub shell: clap_complete::Shell,
}

/// Settings shared by the commands that read a project.
#[derive(Debug, Args)]
pub(crate) struct ProjectArgs {
    /// Project directory. Defaults to the current directory.
    #[arg(default_value = ".")]
    pub path: PathBuf,

    /// AI preset to apply (see `homedeck doctor` for the list).
    #[arg(long)]
    pub preset: Option<String>,

    /// Export profile: one of the five built in, or one of your own from
    /// `~/.project_exporter_profiles.json`.
    #[arg(long)]
    pub profile: Option<String>,

    /// How aggressively to exclude sensitive files.
    #[arg(long, value_enum)]
    pub safe_mode: Option<SafeMode>,

    /// Which files to consider: everything, or only what changed.
    #[arg(long, value_enum)]
    pub diff: Option<DiffMode>,

    /// Token budget; drops the least valuable files to fit. Accepts `200000`, `200k`,
    /// `1M`, or a model name such as `Claude`. An unknown name lists the models that
    /// are available, so there is nothing to look up first.
    #[arg(long, value_parser = crate::settings::parse_budget)]
    pub budget: Option<crate::settings::BudgetSpec>,

    /// Container the bundle is written as. `zip` is the default and what every earlier
    /// release produced; `rar` needs an installed RAR tool (WinRAR's `Rar.exe` or `rar`).
    /// All three can be read back by `verify`, `handoff` and `ask`.
    ///
    /// Shared with the other project commands rather than being `export`-only so
    /// `preview` can report which container an export would produce — the same
    /// reasoning that puts `--budget` here.
    #[arg(long, value_enum)]
    pub archive_format: Option<ArchiveFormat>,
}

#[derive(Debug, Args)]
pub(crate) struct ExportArgs {
    #[command(flatten)]
    pub project: ProjectArgs,

    /// Directory to write the bundle into. Defaults to the project's parent directory.
    #[arg(long)]
    pub out: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub(crate) struct InventoryArgs {
    /// The folder the result folder is created in. Default: the Desktop.
    #[arg(long, value_name = "DIR")]
    pub out: Option<PathBuf>,

    /// Do not read or write secrets (Wi-Fi passwords, recovery keys, product keys).
    #[arg(long)]
    pub no_secrets: bool,

    /// Take the default answer (yes) to every question instead of asking.
    #[arg(long)]
    pub yes: bool,

    /// Run only these sections (comma-separated ids; the plan lists them). Default:
    /// every section.
    #[arg(long, value_name = "ID", value_delimiter = ',')]
    pub sections: Vec<String>,
}

#[derive(Debug, Args)]
pub(crate) struct DoctorArgs {
    /// Copy the activity log (audit 2026-09-07, G-1) into DIR so it can be attached to
    /// a bug report. Home-directory paths inside the copied lines are replaced with
    /// `<home>` first, the same disclosure rule reports already apply to the project
    /// root, so sending the copy does not also hand over the local username.
    #[arg(long, value_name = "DIR")]
    pub collect_logs: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub(crate) struct PreviewArgs {
    #[command(flatten)]
    pub project: ProjectArgs,

    /// Also list the files that would be included.
    #[arg(long)]
    pub list_files: bool,
}

#[derive(Debug, Args)]
pub(crate) struct SanitizeArgs {
    /// Source project directory to read from. Never written to.
    #[arg(long)]
    pub source: PathBuf,

    /// Destination directory the sterile copy is written into. Must not be the same as,
    /// or nested inside, `--source`.
    ///
    /// Optional only when `--archive` is given: then the copy goes to a temporary
    /// folder that is removed afterwards, and the `.7z` is the whole result. Wanting
    /// only an archive should not require inventing a folder to throw away.
    #[arg(long, required_unless_present = "archive")]
    pub out: Option<PathBuf>,

    /// Also pack the finished sterile copy into a single archive at this path.
    ///
    /// The archive contains the copied files and `STERILE_COPY_REPORT.*`, so a
    /// recipient holding only the archive still has the account of what was stripped,
    /// skipped and redacted. The container follows the file extension unless
    /// `--archive-format` says otherwise.
    #[arg(long, value_name = "FILE")]
    pub archive: Option<PathBuf>,

    /// Container for `--archive`. Defaults to whatever the file extension says, and to
    /// `zip` when it says nothing.
    #[arg(long, value_enum)]
    pub archive_format: Option<ArchiveFormat>,

    /// Replace the file named by `--archive` if it already exists. Without this flag an
    /// existing file is never touched and the run stops before doing any work.
    #[arg(long, requires = "archive")]
    pub force: bool,

    /// How aggressively to exclude sensitive files. Defaults to `safe`, matching every
    /// other command that reads a project.
    #[arg(long, value_enum)]
    pub safe_mode: Option<SafeMode>,
}

#[derive(Debug, Args)]
pub(crate) struct HistoryArgs {
    /// Show only runs for this project directory. Defaults to every project.
    #[arg(long)]
    pub path: Option<PathBuf>,

    /// How many runs to show.
    #[arg(long, default_value_t = 20)]
    pub limit: usize,

    /// Instead of listing runs, show which files were added, removed and modified from
    /// run BASE to run TARGET. Takes the `#` numbers the list shows; both runs must be
    /// successful exports of the same project.
    #[arg(
        long,
        num_args = 2,
        value_names = ["BASE", "TARGET"],
        conflicts_with_all = ["path", "limit"]
    )]
    pub compare: Option<Vec<i64>>,
}

impl ProjectArgs {
    /// Collects the flags into the shape [`crate::settings::resolve`] consumes.
    pub(crate) fn overrides(&self) -> crate::settings::Overrides {
        crate::settings::Overrides {
            preset: self.preset.clone(),
            profile: self.profile.clone(),
            safe_mode: self
                .safe_mode
                .map(|mode| mode.as_config_value().to_string()),
            diff: self.diff.map(|mode| mode.as_config_value().to_string()),
            budget: self.budget.clone(),
            archive_format: self
                .archive_format
                .map(|format| format.as_config_value().to_string()),
        }
    }
}
