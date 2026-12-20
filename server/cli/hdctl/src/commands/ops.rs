use serde_json::to_value;
use server_common::api::{Accepted, BackupResult, JobView, ReindexRequest, StatusReport};

use super::Context;
use crate::error::CliError;
use crate::output::{bytes, duration, opt_time, table, time, yes_no};

pub(crate) async fn status(context: &Context) -> Result<(), CliError> {
    let value = context.client.get(&["v1", "status"], &[]).await?;
    context.show(value, render_status)
}

fn render_status(report: StatusReport) -> String {
    let mut out = format!(
        "HomeDeck Server at {}, control API up {}\n",
        time(report.at),
        duration(report.uptime_s)
    );

    let rows: Vec<Vec<String>> = report
        .services
        .iter()
        .map(|service| {
            vec![
                service.service.clone(),
                service.state.clone(),
                opt_time(service.last_heartbeat),
            ]
        })
        .collect();
    out.push_str("\nServices\n");
    out.push_str(&table(&["service", "state", "last heartbeat"], &rows));

    out.push_str("\n\nCollector\n");
    match &report.collector {
        Some(collector) => {
            out.push_str(&format!(
                "state {}, heard {}\n",
                collector.run_state,
                opt_time(report.collector_seen_at)
            ));
            let rows: Vec<Vec<String>> = collector
                .chats
                .iter()
                .map(|chat| {
                    vec![
                        chat.chat_id.to_string(),
                        chat.phase.clone(),
                        chat.last_id.to_string(),
                        chat.records.to_string(),
                        opt_time(chat.newest_date),
                        yes_no(chat.paused),
                    ]
                })
                .collect();
            out.push_str(&table(
                &["chat", "phase", "last id", "records", "newest", "paused"],
                &rows,
            ));
            for warning in &collector.warnings {
                out.push_str(&format!("\nwarning: {warning}"));
            }
        }
        None => out.push_str("no status heard yet"),
    }

    out.push_str("\n\nQueues\n");
    let rows: Vec<Vec<String>> = report
        .queues
        .iter()
        .map(|queue| {
            vec![
                queue.stream.clone(),
                queue.consumer.clone(),
                queue.pending.to_string(),
                queue.ack_pending.to_string(),
                queue.redelivered.to_string(),
            ]
        })
        .collect();
    out.push_str(&table(
        &["stream", "consumer", "pending", "in flight", "redelivered"],
        &rows,
    ));

    out.push_str("\n\n");
    match &report.disk {
        Some(disk) => out.push_str(&format!(
            "Disk {}: {} free of {}\n",
            disk.path,
            bytes(disk.free_bytes),
            bytes(disk.total_bytes)
        )),
        None => out.push_str("Disk: unknown\n"),
    }
    out.push_str(&format!(
        "GPU: {} (night window {}, {})\n",
        report
            .gpu
            .holder
            .as_deref()
            .map_or("free".to_string(), |holder| format!("held by {holder}")),
        report.gpu.night_window,
        if report.gpu.in_night_window {
            "inside it"
        } else {
            "outside it"
        }
    ));
    if let Some(wake) = &report.last_wake {
        out.push_str(&format!(
            "Last wake-up: {}, down {} since {}, {} chats catching up, {} missed jobs\n",
            time(wake.at),
            duration(wake.downtime_s),
            time(wake.down_since),
            wake.chats_catching_up,
            wake.missed_jobs.len()
        ));
    }
    out.push_str(&format!("Failed jobs in 24 h: {}", report.failed_jobs_24h));
    out
}

pub(crate) async fn jobs_list(context: &Context) -> Result<(), CliError> {
    let value = context.client.get(&["v1", "jobs"], &[]).await?;
    context.show(value, |jobs: Vec<JobView>| {
        let rows: Vec<Vec<String>> = jobs
            .iter()
            .map(|job| {
                vec![
                    job.name.clone(),
                    job.cron.clone(),
                    job.timezone.clone(),
                    yes_no(job.enabled),
                    job.misfire.clone(),
                    opt_time(job.last_run_at),
                    opt_time(job.next_run_at),
                    job.last_result.clone().unwrap_or_else(|| "-".to_string()),
                ]
            })
            .collect();
        table(
            &[
                "job", "cron", "zone", "on", "misfire", "last run", "next run", "result",
            ],
            &rows,
        )
    })
}

pub(crate) async fn jobs_run(context: &Context, name: &str) -> Result<(), CliError> {
    let value = context
        .client
        .post(&["v1", "jobs", name, "run"], None)
        .await?;
    context.show(value, |done: Accepted| {
        format!(
            "Job started{}.",
            done.job_id.map(|id| format!(" ({id})")).unwrap_or_default()
        )
    })
}

pub(crate) async fn reindex(
    context: &Context,
    chat: Option<String>,
    from: Option<String>,
) -> Result<(), CliError> {
    let body = ReindexRequest { chat, from };
    let value = context
        .client
        .post(
            &["v1", "reindex"],
            Some(to_value(&body).map_err(CliError::other)?),
        )
        .await?;
    context.show(value, |done: Accepted| {
        format!(
            "Reindex requested{}.",
            done.job_id.map(|id| format!(" ({id})")).unwrap_or_default()
        )
    })
}

pub(crate) async fn backup_now(context: &Context) -> Result<(), CliError> {
    let value = context
        .client
        .call(
            crate::client::Target::Api,
            reqwest::Method::POST,
            &["v1", "backup"],
            &[],
            None,
            crate::client::LONG * 15,
        )
        .await?;
    context.show(value, |result: BackupResult| {
        format!(
            "Backup written to {} ({}, {:.1} s); {} kept.",
            result.file,
            bytes(result.bytes),
            result.took_s,
            result.kept
        )
    })
}

#[cfg(test)]
mod tests;
