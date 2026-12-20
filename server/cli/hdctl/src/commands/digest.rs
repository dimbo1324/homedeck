use serde_json::to_value;
use server_common::api::{Accepted, BuildDigest, DigestView};

use super::Context;
use crate::args::DigestCommand;
use crate::error::CliError;
use crate::output::{opt_time, table, time};

pub(crate) async fn run(context: &Context, command: DigestCommand) -> Result<(), CliError> {
    match command {
        DigestCommand::Create { period, target } => {
            let body = BuildDigest {
                period,
                target,
                ..BuildDigest::default()
            };
            let value = context
                .client
                .post(
                    &["v1", "digests"],
                    Some(to_value(&body).map_err(CliError::other)?),
                )
                .await?;
            context.show(value, |done: Accepted| {
                format!(
                    "Digest build requested{}{}.",
                    done.detail
                        .map(|period| format!(" for {period}"))
                        .unwrap_or_default(),
                    done.job_id
                        .map(|id| format!(" (job {id})"))
                        .unwrap_or_default()
                )
            })
        }
        DigestCommand::List { status } => {
            let query: Vec<(&str, String)> = status
                .into_iter()
                .map(|status| ("status", status))
                .collect();
            let value = context.client.get(&["v1", "digests"], &query).await?;
            context.show(value, |digests: Vec<DigestView>| {
                if digests.is_empty() {
                    return "No digests.".to_string();
                }
                let rows: Vec<Vec<String>> = digests
                    .iter()
                    .map(|digest| {
                        vec![
                            digest.id.to_string(),
                            status_word(digest),
                            digest.target.clone(),
                            format!("{} .. {}", time(digest.period_from), time(digest.period_to)),
                            time(digest.created_at),
                            opt_time(digest.publish_at),
                        ]
                    })
                    .collect();
                table(
                    &[
                        "id",
                        "status",
                        "target",
                        "period",
                        "created",
                        "publishes at",
                    ],
                    &rows,
                )
            })
        }
        DigestCommand::Show { id } => {
            let value = context
                .client
                .get(&["v1", "digests", &id.to_string()], &[])
                .await?;
            context.show(value, |digest: DigestView| {
                format!(
                    "Digest {} ({}), target {}\nperiod {} .. {}\n\n{}",
                    digest.id,
                    status_word(&digest),
                    digest.target,
                    time(digest.period_from),
                    time(digest.period_to),
                    digest
                        .content_md
                        .unwrap_or_else(|| "(no text yet)".to_string())
                )
            })
        }
        DigestCommand::Approve { id } => act(context, id, "approve").await,
        DigestCommand::Publish { id } => act(context, id, "publish").await,
        DigestCommand::Reject { id } => act(context, id, "reject").await,
    }
}

fn status_word(digest: &DigestView) -> String {
    serde_json::to_value(digest.status)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| "?".to_string())
}

async fn act(context: &Context, id: i64, action: &str) -> Result<(), CliError> {
    let value = context
        .client
        .post(&["v1", "digests", &id.to_string(), action], None)
        .await?;
    context.show(value, |digest: DigestView| {
        format!("Digest {} is now {}.", digest.id, status_word(&digest))
    })
}

#[cfg(test)]
mod tests;
