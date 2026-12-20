mod chats;
mod digest;
mod ops;
mod query;
mod telegram;

use std::io::{BufRead, IsTerminal, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::args::{BackupCommand, Command, JobsCommand};
use crate::client::{Client, decode};
use crate::error::CliError;
use crate::output::print_json;

pub(crate) struct Context {
    pub(crate) client: Client,
    pub(crate) json: bool,
}

impl Context {
    /// With `--json` prints the answer as it came; otherwise decodes it and prints `human`.
    pub(crate) fn show<T>(&self, value: Value, human: impl FnOnce(T) -> String) -> Result<(), CliError>
    where
        T: DeserializeOwned,
    {
        if self.json {
            return print_json(&value);
        }
        println!("{}", human(decode(value)?));
        Ok(())
    }

    pub(crate) fn show_as_json<T: Serialize>(&self, value: &T) -> Result<(), CliError> {
        print_json(value)
    }
}

/// Asks `question [y/N]` on the terminal. Without `--yes` and without a terminal there is no
/// one to ask, which is a usage error rather than a silent yes.
pub(crate) fn confirm(question: &str, yes: bool) -> Result<(), CliError> {
    if yes {
        return Ok(());
    }
    if !std::io::stdin().is_terminal() {
        return Err(CliError::usage("this needs confirmation: run it in a terminal or pass --yes"));
    }
    eprint!("{question} [y/N] ");
    std::io::stderr().flush().map_err(CliError::other)?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer).map_err(CliError::other)?;
    if matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        Ok(())
    } else {
        Err(CliError::other("cancelled"))
    }
}

pub(crate) async fn dispatch(context: &Context, command: Command) -> Result<(), CliError> {
    match command {
        Command::Status => ops::status(context).await,
        Command::Chats(command) => chats::run(context, command).await,
        Command::Telegram(command) => telegram::run(context, command).await,
        Command::Search(args) => query::search(context, args).await,
        Command::Ask(args) => query::ask(context, args).await,
        Command::Hot { period } => query::hot(context, &period).await,
        Command::Digest(command) => digest::run(context, command).await,
        Command::Jobs(JobsCommand::List) => ops::jobs_list(context).await,
        Command::Jobs(JobsCommand::Run { name }) => ops::jobs_run(context, &name).await,
        Command::Reindex { chat, from } => ops::reindex(context, chat, from).await,
        Command::Backup(BackupCommand::Now) => ops::backup_now(context).await,
    }
}
