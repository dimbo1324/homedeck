use clap::{Args, Subcommand};

use super::ArchiveArgs;

#[derive(Debug, Args)]
pub(crate) struct AssistantArgs {
    #[command(subcommand)]
    pub command: AssistantCommand,
}

#[derive(Debug, Subcommand)]
pub(crate) enum AssistantCommand {
    /// Ask a question about the Telegram archive and print the answer with its sources.
    ///
    /// The model finds facts only through the search tools; names are replaced by aliases,
    /// secrets and phone numbers are masked, and every request is recorded in the sent log.
    /// The `demo` profile answers on this computer with no key and no network; any other
    /// profile needs the integration switched on in the settings and, for a cloud one, a key
    /// stored with `homedeck key --profile <id> set`.
    Ask(AssistantAskArgs),
    /// List the profiles (where a question may go) and say which is active.
    Profiles,
}

#[derive(Debug, Args)]
pub(crate) struct AssistantAskArgs {
    /// The question, in quotes.
    pub question: String,

    /// The profile to use. Default: the active one in the assistant's settings.
    #[arg(long, value_name = "ID")]
    pub profile: Option<String>,

    /// Search only this period, whatever the model asks for: 7d, "last week", 2026-11.
    #[arg(long)]
    pub period: Option<String>,

    /// Go on in a conversation that already exists (its id is printed by a first question).
    #[arg(long, value_name = "ID")]
    pub conversation: Option<String>,

    #[command(flatten)]
    pub archive: ArchiveArgs,
}
