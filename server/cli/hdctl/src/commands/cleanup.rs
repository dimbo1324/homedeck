use std::io::{BufRead, IsTerminal, Write};

use reqwest::Method;
use serde_json::to_value;
use server_common::api::{
    CleanupPlan, CleanupPrepareRequest, CleanupResult, CleanupRunRequest, CleanupTarget,
    CleanupTargetView, consequence,
};

use super::Context;
use crate::args::CleanupArgs;
use crate::client::{LONG, Target, decode};
use crate::error::CliError;
use crate::output::{bytes, table};

pub(crate) async fn run(context: &Context, args: CleanupArgs) -> Result<(), CliError> {
    let terminal = std::io::stdin().is_terminal();
    run_with(context, args, terminal, &mut std::io::stdin().lock()).await
}

pub(crate) async fn run_with(
    context: &Context,
    args: CleanupArgs,
    terminal: bool,
    input: &mut impl BufRead,
) -> Result<(), CliError> {
    let targets = chosen(&args)?;
    let body = to_value(CleanupPrepareRequest { targets }).map_err(CliError::other)?;
    let value = context
        .client
        .post(&["v1", "cleanup", "prepare"], Some(body))
        .await?;
    let plan: CleanupPlan = decode(value)?;
    if !context.json {
        context.emit(&render_plan(&plan));
    }
    let phrase = confirmation(&plan, args.yes, terminal, input)?;
    let body = to_value(CleanupRunRequest {
        token: plan.token,
        phrase,
    })
    .map_err(CliError::other)?;
    let value = context
        .client
        .call(
            Target::Api,
            Method::POST,
            &["v1", "cleanup", "run"],
            &[],
            Some(body),
            LONG * 10,
        )
        .await?;
    context.show(value, render_result)
}

pub(crate) fn chosen(args: &CleanupArgs) -> Result<Vec<CleanupTarget>, CliError> {
    if args.all {
        return Ok(CleanupTarget::ALL.to_vec());
    }
    let flags = [
        (args.database, CleanupTarget::Database),
        (args.logs, CleanupTarget::Logs),
        (args.backups, CleanupTarget::Backups),
        (args.archive, CleanupTarget::Archive),
        (args.exports, CleanupTarget::Exports),
    ];
    let targets: Vec<CleanupTarget> = flags
        .into_iter()
        .filter_map(|(chosen, target)| chosen.then_some(target))
        .collect();
    if targets.is_empty() {
        return Err(CliError::usage(
            "choose what to remove: --database, --logs, --backups, --archive, --exports or --all",
        ));
    }
    Ok(targets)
}

/// The phrase to send, if one was needed. Removing everything needs it typed, with or without
/// `--yes`; a smaller cleanup needs a yes. Neither is possible without a terminal.
fn confirmation(
    plan: &CleanupPlan,
    yes: bool,
    terminal: bool,
    input: &mut impl BufRead,
) -> Result<Option<String>, CliError> {
    if plan.needs_phrase {
        let phrase = plan.phrase.clone().unwrap_or_default();
        if !terminal {
            return Err(CliError::usage(
                "removing everything needs the phrase typed in a terminal",
            ));
        }
        eprint!("Type {phrase} to remove everything: ");
        std::io::stderr().flush().map_err(CliError::other)?;
        let mut typed = String::new();
        input.read_line(&mut typed).map_err(CliError::other)?;
        return Ok(Some(typed.trim().to_string()));
    }
    super::confirm_with(
        "Remove these now? This cannot be undone.",
        yes,
        terminal,
        input,
    )?;
    Ok(None)
}

fn render_plan(plan: &CleanupPlan) -> String {
    let mut out = String::from("This will be removed\n");
    out.push_str(&targets_table(&plan.remove));
    if !plan.keep.is_empty() {
        out.push_str("\n\nThis stays\n");
        out.push_str(&targets_table(&plan.keep));
    }
    if !plan.consequences.is_empty() {
        out.push_str("\n\nWhat it means\n");
        for code in &plan.consequences {
            out.push_str(&format!("- {}\n", consequence_text(code)));
        }
    }
    out
}

fn targets_table(views: &[CleanupTargetView]) -> String {
    let rows: Vec<Vec<String>> = views
        .iter()
        .map(|view| {
            vec![
                view.target.as_str().to_string(),
                bytes(view.bytes),
                view.items.to_string(),
                view.error.clone().unwrap_or_default(),
            ]
        })
        .collect();
    table(&["target", "size", "items", "problem"], &rows)
}

fn render_result(result: CleanupResult) -> String {
    let rows: Vec<Vec<String>> = result
        .steps
        .iter()
        .map(|step| {
            vec![
                step.target.as_str().to_string(),
                step.outcome.clone(),
                bytes(step.bytes),
                step.items.to_string(),
                step.reason.clone().unwrap_or_default(),
            ]
        })
        .collect();
    format!(
        "Cleanup {} in {:.1} s\n{}",
        result.outcome,
        result.took_s,
        table(&["target", "outcome", "size", "items", "reason"], &rows)
    )
}

pub(crate) fn consequence_text(code: &str) -> &str {
    match code {
        consequence::DATABASE_IS_REBUILT_FROM_ARCHIVE => {
            "the database is rebuilt from the archive, which takes a while"
        }
        consequence::SEARCH_EMPTY_UNTIL_REINDEXED => {
            "search finds nothing until the archive is indexed again"
        }
        consequence::ENRICHMENT_IS_REDONE => {
            "transcripts, picture descriptions and link pages are made again"
        }
        consequence::DIGESTS_AND_CONVERSATIONS_LOST => {
            "digests, the agent's conversations and its answer cache are lost"
        }
        consequence::SEARCH_LOSES_OLD_MESSAGES => {
            "search loses the old messages for good: nothing is left to rebuild them from"
        }
        consequence::OLD_MESSAGES_ONLY_IN_DATABASE => {
            "the old messages stay only in the database; a reindex cannot bring them back"
        }
        consequence::COLLECTION_RESTARTS_FROM_TELEGRAM => {
            "collection starts again from Telegram, as far back as it allows"
        }
        consequence::COLLECTOR_RESTARTS => "the collector stops for a moment and starts again",
        consequence::NO_BACKUP_LEFT => "no backup is left",
        consequence::NO_WAY_BACK => "there is no copy of anything left: this cannot be restored",
        consequence::OLD_LOGS_LOST => "the archived logs are lost",
        consequence::CONTAINER_LOGS_STAY => {
            "Docker's own rotated log files stay: they cannot be removed from here"
        }
        consequence::EXPORTS_LOST => "the exported files are lost",
        other => other,
    }
}

#[cfg(test)]
mod tests;
