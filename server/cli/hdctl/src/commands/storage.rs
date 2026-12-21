//! `hdctl storage list|switch|join` (docs/storage-parts.md).

use std::io::{BufRead, IsTerminal};

use reqwest::Method;
use serde_json::to_value;
use server_common::api::{
    StorageOverview, StoragePartView, StorageSwitchPlan, StorageSwitchPrepareRequest,
    StorageSwitchResult, StorageSwitchRunRequest,
};

use super::Context;
use crate::args::{StorageCommand, StorageJoinArgs, StorageSwitchArgs};
use crate::client::{LONG, Target, decode};
use crate::error::CliError;
use crate::output::{bytes, opt_time, table};

mod join;

pub(crate) async fn run(context: &Context, command: StorageCommand) -> Result<(), CliError> {
    match command {
        StorageCommand::List => list(context).await,
        StorageCommand::Switch(args) => {
            let terminal = std::io::stdin().is_terminal();
            switch_with(context, args, terminal, &mut std::io::stdin().lock()).await
        }
        StorageCommand::Join(args) => join_parts(context, &args),
    }
}

async fn list(context: &Context) -> Result<(), CliError> {
    let value = context.client.get(&["v1", "storage"], &[]).await?;
    context.show(value, render_overview)
}

pub(crate) fn render_overview(overview: StorageOverview) -> String {
    let rows: Vec<Vec<String>> = overview.parts.iter().map(part_row).collect();
    let mut out = table(
        &[
            "part",
            "folder",
            "online",
            "writes",
            "chats",
            "messages",
            "size",
            "first",
            "last",
            "seen",
            "away since",
        ],
        &rows,
    );
    if overview.busy {
        out.push_str("\n\nA switch, a backup, a check or a cleanup is running.");
    }
    out
}

fn part_row(part: &StoragePartView) -> Vec<String> {
    let state = match (part.attached, part.online) {
        (_, true) => "yes".to_string(),
        (true, false) => "no (not found)".to_string(),
        (false, false) => "detached".to_string(),
    };
    vec![
        part.number.to_string(),
        part.host_path.clone(),
        state,
        if part.active_for.is_empty() {
            "-".to_string()
        } else {
            part.active_for.join(",")
        },
        part.chats.to_string(),
        part.messages.to_string(),
        bytes(u64::try_from(part.bytes).unwrap_or(0)),
        opt_time(part.first_at),
        opt_time(part.last_at),
        opt_time(part.last_seen_at),
        opt_time(part.offline_since),
    ]
}

pub(crate) async fn switch_with(
    context: &Context,
    args: StorageSwitchArgs,
    terminal: bool,
    input: &mut impl BufRead,
) -> Result<(), CliError> {
    let body = to_value(StorageSwitchPrepareRequest {
        number: args.number,
        only: args.only.clone(),
    })
    .map_err(CliError::other)?;
    let value = context
        .client
        .post(&["v1", "storage", "switch", "prepare"], Some(body))
        .await?;
    let plan: StorageSwitchPlan = decode(value)?;
    if !context.json {
        context.emit(&render_plan(&plan));
    }
    super::confirm_with("Write to this part from now on?", args.yes, terminal, input)?;
    let body = to_value(StorageSwitchRunRequest { token: plan.token }).map_err(CliError::other)?;
    let value = context
        .client
        .call(
            Target::Api,
            Method::POST,
            &["v1", "storage", "switch", "run"],
            &[],
            Some(body),
            LONG * 10,
        )
        .await?;
    context.show(value, render_result)
}

fn render_plan(plan: &StorageSwitchPlan) -> String {
    let mut out = format!(
        "Part {} will take: {}\n",
        plan.number,
        plan.kinds.join(", ")
    );
    for code in &plan.consequences {
        out.push_str(&format!("- {}\n", consequence_text(code)));
    }
    out
}

fn consequence_text(code: &str) -> &str {
    match code {
        "collection_pauses_for_a_minute" => "collection stops for about a minute",
        "recent_months_are_copied" => "the recent months of every chat are copied to the new part",
        "the_old_archive_becomes_read_only" => "the old archive stays as it is and is only read",
        "new_backups_go_to_the_new_part" => "new backups are written to the new part",
        "new_exports_go_to_the_new_part" => "new exports are written to the new part",
        "nothing_already_written_is_moved" => "nothing already written is moved or deleted",
        other => other,
    }
}

fn render_result(result: StorageSwitchResult) -> String {
    let rows: Vec<Vec<String>> = result
        .steps
        .iter()
        .map(|step| {
            vec![
                step.kind.clone(),
                step.outcome.clone(),
                step.chats.to_string(),
                step.files.to_string(),
                bytes(step.bytes),
                step.reason.clone().unwrap_or_default(),
            ]
        })
        .collect();
    format!(
        "Switch to part {}: {} in {:.1} s\n{}",
        result.number,
        result.outcome,
        result.took_s,
        table(
            &["kind", "outcome", "chats", "files", "size", "reason"],
            &rows
        )
    )
}

fn join_parts(context: &Context, args: &StorageJoinArgs) -> Result<(), CliError> {
    let report = join::run(args)?;
    if context.json {
        return context.show_as_json(&serde_json::json!({
            "chats": report.chats,
            "months": report.months,
            "records": report.records,
            "media_files": report.media_files,
            "parts": report.parts,
        }));
    }
    context.emit(&format!(
        "Joined {} parts into one archive: {} chats, {} months, {} records, {} media files.\n\
         The parts were not changed. Open the folder with homedeck, or point the collector at it.",
        report.parts.len(),
        report.chats,
        report.months,
        report.records,
        report.media_files,
    ));
    Ok(())
}

#[cfg(test)]
mod tests;
