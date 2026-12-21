//! `hdctl check` (Q73 item 7): one command that proves the system works after an update. It
//! writes an invented chat into the archive folder, waits for the index, searches it in three
//! languages, asks the agent one question and checks the citation, and then removes the chat
//! again, also when a step fails. It runs on the host, where the archive folder is writable.

mod chat;
#[cfg(test)]
mod fixtures;
mod outcome;
mod remote;
mod steps;

use std::future::Future;

use homedeck_chats::time::UtcSeconds;
use jiff::Timestamp;

use self::outcome::{Outcome, Step, Verdict, human, json, verdict};
use self::steps::{Env, ModelKey, Timing};
use crate::args::{CheckArgs, Cli};
use crate::client::Client;
use crate::doctor::secrets::{Kind, SECRETS};
use crate::error::CliError;
use crate::layout::{Layout, Mode};

const AI_PROFILE: &str = "ai";

struct Report {
    steps: Vec<Step>,
    broken: bool,
}

impl Report {
    /// Runs `work` unless an earlier step failed; a step that does not run says so.
    async fn step(&mut self, title: impl Into<String>, work: impl Future<Output = Outcome>) {
        let outcome = if self.broken {
            Outcome::NotRun("an earlier step failed".to_string())
        } else {
            work.await
        };
        self.broken |= outcome.is_failure();
        self.steps.push(Step {
            title: title.into(),
            outcome,
        });
    }

    fn last_ran(&self) -> bool {
        self.steps
            .last()
            .is_some_and(|step| !matches!(step.outcome, Outcome::NotRun(_)))
    }
}

pub(crate) async fn execute(env: &Env<'_>) -> Vec<Step> {
    let mut report = Report {
        steps: Vec::new(),
        broken: false,
    };
    report.step("Reach the system", steps::reach(env)).await;
    report.step("Clear the last run", steps::prepare(env)).await;
    report
        .step("Write the invented chat", async { steps::write(env) })
        .await;
    let written = report.last_ran();
    report.step("Wait for the index", steps::index(env)).await;
    for probe in &chat::PROBES {
        report
            .step(
                format!("Search in {}", probe.language),
                steps::search(env, probe),
            )
            .await;
    }
    report.step("Ask the agent", steps::ask(env)).await;
    let cleaned = if written {
        steps::cleanup(env).await
    } else {
        Outcome::NotRun("nothing was written".to_string())
    };
    report.steps.push(Step {
        title: "Clean up".to_string(),
        outcome: cleaned,
    });
    report.steps
}

fn model_key(layout: &Layout) -> ModelKey {
    if layout.secrets_dir.is_none() {
        return ModelKey::Unknown;
    }
    let filled = SECRETS
        .iter()
        .filter(|(_, kind)| *kind == Kind::Provider)
        .any(|(name, _)| layout.read_secret_text(name).is_some());
    if filled {
        ModelKey::Present
    } else {
        ModelKey::Absent
    }
}

fn agent_profile_is_on(layout: &Layout) -> bool {
    layout.value("COMPOSE_PROFILES").is_none_or(|profiles| {
        profiles
            .split(',')
            .any(|profile| profile.trim() == AI_PROFILE)
    })
}

pub(crate) async fn run(cli: &Cli, args: &CheckArgs) -> Result<(), CliError> {
    let layout = Layout::from_process(args.deploy_dir.as_deref());
    if layout.mode == Mode::Container {
        return Err(CliError::usage(
            "run hdctl check on the host, from the repository: the archive folder is mounted read-only in this container",
        ));
    }
    let archive = layout
        .paths
        .as_ref()
        .map(|paths| paths.archive.clone())
        .ok_or_else(|| {
            CliError::usage(
                "the data folder is not known: run from the repository or pass --deploy-dir <server/deploy>",
            )
        })?;
    let token = crate::resolve_token(cli)
        .or_else(|error| layout.read_secret_text("internal_token").ok_or(error))?;
    let client = Client::new(cli.api.clone(), cli.agent.clone(), token)?;
    let env = Env {
        client: &client,
        archive: &archive,
        agent_on: agent_profile_is_on(&layout),
        key: model_key(&layout),
        timing: Timing::from_wait(args.wait),
        now: UtcSeconds(Timestamp::now().as_second()),
    };
    let steps = execute(&env).await;
    let at = Timestamp::now();
    let text = if cli.json {
        json(at, &steps)?
    } else {
        human(at, &steps)
    };
    println!("{text}");
    match verdict(&steps) {
        Verdict::AllWorks { .. } => Ok(()),
        Verdict::Broke { step, .. } => {
            Err(CliError::other(format!("the check broke at \"{step}\"")))
        }
    }
}

#[cfg(test)]
mod tests;
