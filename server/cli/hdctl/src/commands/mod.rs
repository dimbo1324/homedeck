mod chats;
mod cleanup;
mod digest;
mod export;
mod ops;
mod query;
mod report;
mod spending;
mod storage;
mod telegram;

use std::io::{BufRead, IsTerminal, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::args::{BackupCommand, Command, JobsCommand};
use crate::client::{Client, decode};
use crate::error::CliError;
use crate::output::pretty_json;

pub(crate) struct Context {
    pub(crate) client: Client,
    pub(crate) json: bool,
    #[cfg(test)]
    pub(crate) captured: std::sync::Mutex<String>,
}

impl Context {
    pub(crate) fn new(client: Client, json: bool) -> Self {
        Self {
            client,
            json,
            #[cfg(test)]
            captured: std::sync::Mutex::default(),
        }
    }

    /// Writes one answer to standard output (and, in tests, to a buffer).
    pub(crate) fn emit(&self, text: &str) {
        #[cfg(test)]
        {
            let mut captured = self.captured.lock().expect("a lock");
            captured.push_str(text);
            captured.push('\n');
        }
        println!("{text}");
    }

    /// With `--json` prints the answer as it came; otherwise decodes it and prints `human`.
    pub(crate) fn show<T>(
        &self,
        value: Value,
        human: impl FnOnce(T) -> String,
    ) -> Result<(), CliError>
    where
        T: DeserializeOwned,
    {
        if self.json {
            self.emit(&pretty_json(&value)?);
            return Ok(());
        }
        self.emit(&human(decode(value)?));
        Ok(())
    }

    pub(crate) fn show_as_json<T: Serialize>(&self, value: &T) -> Result<(), CliError> {
        self.emit(&pretty_json(value)?);
        Ok(())
    }
}

/// Asks `question [y/N]` on the terminal. Without `--yes` and without a terminal there is no
/// one to ask, which is a usage error rather than a silent yes.
pub(crate) fn confirm(question: &str, yes: bool) -> Result<(), CliError> {
    confirm_with(
        question,
        yes,
        std::io::stdin().is_terminal(),
        &mut std::io::stdin().lock(),
    )
}

pub(crate) fn confirm_with(
    question: &str,
    yes: bool,
    terminal: bool,
    input: &mut impl BufRead,
) -> Result<(), CliError> {
    if yes {
        return Ok(());
    }
    if !terminal {
        return Err(CliError::usage(
            "this needs confirmation: run it in a terminal or pass --yes",
        ));
    }
    eprint!("{question} [y/N] ");
    std::io::stderr().flush().map_err(CliError::other)?;
    let mut answer = String::new();
    input.read_line(&mut answer).map_err(CliError::other)?;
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
        Command::Rate { id, rating } => query::rate(context, id, rating).await,
        Command::Hot { period } => query::hot(context, &period).await,
        Command::Digest(command) => digest::run(context, command).await,
        Command::Jobs(JobsCommand::List) => ops::jobs_list(context).await,
        Command::Jobs(JobsCommand::Run { name }) => ops::jobs_run(context, &name).await,
        Command::Reindex { chat, from } => ops::reindex(context, chat, from).await,
        Command::Backup(BackupCommand::Now) => ops::backup_now(context).await,
        Command::Backup(BackupCommand::List) => ops::backup_list(context).await,
        Command::Backup(BackupCommand::Check { id }) => ops::backup_check(context, id).await,
        Command::Cleanup(args) => cleanup::run(context, args).await,
        Command::Report { kind, fresh } => report::run(context, kind, fresh).await,
        Command::Storage(command) => storage::run(context, command).await,
        Command::Spending => spending::run(context).await,
        Command::Export => export::run(context).await,
        Command::Doctor(_) | Command::Check(_) => Err(CliError::other(
            "doctor and check run before a token exists and are not dispatched here",
        )),
    }
}

#[cfg(test)]
mod tests;
