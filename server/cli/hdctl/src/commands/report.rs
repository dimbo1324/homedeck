use std::fmt::Write as _;

use reqwest::Method;
use server_common::api::{Finding, MorningReport, Verdict, WeeklyReport};

use super::Context;
use crate::args::ReportChoice;
use crate::client::{LONG, Target, decode};
use crate::error::CliError;
use crate::output::{bytes, opt_time, time};

pub(crate) async fn run(
    context: &Context,
    kind: ReportChoice,
    fresh: bool,
) -> Result<(), CliError> {
    let (name, query) = match kind {
        ReportChoice::Morning => ("morning", fresh_query(fresh)),
        ReportChoice::Weekly => ("weekly", fresh_query(fresh)),
    };
    let value = context
        .client
        .call(
            Target::Api,
            Method::GET,
            &["v1", "reports", name],
            &query,
            None,
            LONG * 3,
        )
        .await?;
    match kind {
        ReportChoice::Morning => {
            context.show(value, |report: MorningReport| render_morning(&report))
        }
        ReportChoice::Weekly => {
            let report: WeeklyReport = decode(value.clone())?;
            context.show(value, |_: WeeklyReport| render_weekly(&report))
        }
    }
}

fn fresh_query(fresh: bool) -> Vec<(&'static str, String)> {
    if fresh {
        vec![("fresh", "true".to_string())]
    } else {
        Vec::new()
    }
}

fn finding(item: &Finding) -> String {
    let mut line = format!("  - {}", item.code);
    if let Some(subject) = &item.subject {
        let _ = write!(line, " {subject}");
    }
    if let Some(value) = item.value {
        let _ = write!(line, " ({value})");
    }
    line
}

fn section(out: &mut String, title: &str, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let _ = writeln!(out, "\n{title}");
    for line in lines {
        let _ = writeln!(out, "  {line}");
    }
}

pub(crate) fn render_morning(report: &MorningReport) -> String {
    let mut out = format!("Morning report, {}\n", time(report.at));
    match report.verdict {
        Verdict::Fine => out.push_str("Verdict: fine\n"),
        Verdict::Look => {
            out.push_str("Verdict: look at this\n");
            for reason in &report.reasons {
                let _ = writeln!(out, "{}", finding(reason));
            }
        }
    }
    let services: Vec<String> = report
        .services
        .iter()
        .map(|item| format!("{}: {}", item.service, item.state))
        .collect();
    section(&mut out, "Services", &services);
    let volumes: Vec<String> = report
        .volumes
        .iter()
        .map(|item| {
            format!(
                "{}: {} free of {} ({:.1}%)",
                item.volume,
                bytes(item.free_bytes),
                bytes(item.total_bytes),
                item.free_percent
            )
        })
        .collect();
    section(&mut out, "Volumes", &volumes);
    let backup = &report.backup;
    let mut backups = vec![format!(
        "last {} {} {}, kept {}",
        opt_time(backup.last_at),
        backup.last_bytes.map(bytes).unwrap_or_default(),
        backup.last_result.clone().unwrap_or_default(),
        backup.kept
    )];
    backups.push(format!(
        "restore check {} {}",
        opt_time(report.restore_check.last_at),
        match report.restore_check.ok {
            Some(true) => "ok",
            Some(false) => "failed",
            None => "never run",
        }
    ));
    section(&mut out, "Backups", &backups);
    let mut failures = vec![format!("failed jobs: {}", report.failures.failed_jobs)];
    failures.extend(
        report
            .failures
            .alerts
            .iter()
            .map(|item| format!("alert {}: {}", item.name, item.count)),
    );
    failures.extend(
        report
            .failures
            .processes
            .iter()
            .map(|item| format!("process {}: {}", item.name, item.count)),
    );
    section(&mut out, "Failures, 24 h", &failures);
    let queues: Vec<String> = report
        .queues
        .iter()
        .map(|item| {
            format!(
                "{}/{}: {} pending",
                item.stream, item.consumer, item.pending
            )
        })
        .collect();
    section(&mut out, "Queues", &queues);
    section(
        &mut out,
        "Collected",
        &[format!(
            "{} messages, {} chats",
            report.collected.messages, report.collected.chats
        )],
    );
    let models: Vec<String> = if report.models_known {
        report
            .models
            .iter()
            .map(|row| {
                format!(
                    "{}: {} requests, {} tokens, {} failures",
                    row.model_group,
                    row.requests,
                    row.prompt_tokens + row.completion_tokens,
                    row.failures
                )
            })
            .collect()
    } else {
        vec!["the spend log could not be read".to_string()]
    };
    section(&mut out, "Models, 24 h", &models);
    if let Some(spending) = &report.spending {
        section(
            &mut out,
            "Spending today",
            &super::spending::summary_lines(spending),
        );
    }
    let jobs: Vec<String> = report
        .next_jobs
        .iter()
        .map(|job| format!("{} at {}", job.name, time(job.at)))
        .collect();
    section(&mut out, "Next jobs", &jobs);
    out.trim_end().to_string()
}

pub(crate) fn render_weekly(report: &WeeklyReport) -> String {
    let mut out = format!(
        "Weekly report, {} to {} ({} days of history{})\n",
        time(report.week_from),
        time(report.week_to),
        report.history_days,
        if report.enough_history {
            ""
        } else {
            ", too little to compare"
        }
    );
    let observations: Vec<String> = report
        .observations
        .iter()
        .map(|item| finding(item).trim_start().to_string())
        .collect();
    section(&mut out, "Look at", &observations);
    for (title, items) in [
        ("Slowest", &report.slowest),
        ("Slower than before", &report.slower),
    ] {
        let lines: Vec<String> = items
            .iter()
            .map(|item| {
                format!(
                    "{}: {} runs, p50 {} ms, p95 {} ms",
                    item.process, item.runs, item.p50_ms, item.p95_ms
                )
            })
            .collect();
        section(&mut out, title, &lines);
    }
    for (title, items) in [
        ("Failures", &report.failures),
        ("New failures", &report.new_failures),
    ] {
        let lines: Vec<String> = items
            .iter()
            .map(|item| {
                format!(
                    "{} {}: {} of {} ({:.1}%)",
                    item.process, item.error, item.count, item.runs, item.percent
                )
            })
            .collect();
        section(&mut out, title, &lines);
    }
    for (title, ranking) in [
        ("Tools", &report.tools),
        ("Commands", &report.commands),
        ("Presets", &report.presets),
    ] {
        let mut lines: Vec<String> = ranking
            .most
            .iter()
            .map(|item| format!("{}: {}", item.name, item.count))
            .collect();
        if !ranking.never.is_empty() {
            lines.push(format!("never used: {}", ranking.never.join(", ")));
        }
        if !ranking.idle.is_empty() {
            lines.push(format!("silent this week: {}", ranking.idle.join(", ")));
        }
        section(&mut out, title, &lines);
    }
    let models: Vec<String> = report
        .models
        .iter()
        .map(|item| {
            format!(
                "{}: {} calls, {} failed, {} fallbacks, {} tokens",
                item.alias,
                item.calls,
                item.failed,
                item.fallbacks,
                item.tokens_in + item.tokens_out
            )
        })
        .collect();
    section(&mut out, "Models", &models);
    section(
        &mut out,
        "Spending",
        &super::spending::week_lines(&report.spending),
    );
    let growth: Vec<String> = report
        .growth
        .iter()
        .map(|item| {
            let change = item
                .change_percent
                .map(|value| format!(" ({value:+.1}%)"))
                .unwrap_or_default();
            format!("{}: {}{change}", item.subject, item.current)
        })
        .collect();
    section(&mut out, "Growth", &growth);
    let forecasts: Vec<String> = report
        .disk_forecasts
        .iter()
        .map(|item| {
            let left = item
                .days_left
                .map(|days| format!("full in about {days} days"))
                .unwrap_or_else(|| "not shrinking".to_string());
            format!("{}: {} free, {left}", item.volume, bytes(item.free_bytes))
        })
        .collect();
    section(&mut out, "Disk forecast", &forecasts);
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests;
