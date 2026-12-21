//! The morning and the weekly report as text a person reads: plain for a terminal (`hdctl
//! report`), Markdown for the notes exported to Obsidian. One wording for both.

use std::fmt::Write as _;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::api::{
    ChainState, Finding, MorningReport, SpendingReport, SpendingStatus, SpendingWeek, Verdict,
    WeeklyReport,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Plain,
    Markdown,
}

impl Style {
    fn indent(self) -> &'static str {
        match self {
            Self::Plain => "  ",
            Self::Markdown => "",
        }
    }

    /// Markdown wants an empty line between a heading, a paragraph and a list.
    fn gap(self) -> &'static str {
        match self {
            Self::Plain => "",
            Self::Markdown => "\n",
        }
    }
}

fn moment(at: Timestamp, zone: &TimeZone) -> String {
    at.to_zoned(zone.clone())
        .strftime("%Y-%m-%d %H:%M:%S %:z")
        .to_string()
}

fn heading(style: Style, title: &str) -> String {
    match style {
        Style::Plain => format!("{title}\n"),
        Style::Markdown => format!("# {title}\n"),
    }
}

fn section(out: &mut String, style: Style, title: &str, lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let bullet = match style {
        Style::Plain => {
            let _ = writeln!(out, "\n{title}");
            "  "
        }
        Style::Markdown => {
            let _ = writeln!(out, "\n## {title}\n");
            "- "
        }
    };
    for line in lines {
        let _ = writeln!(out, "{bullet}{line}");
    }
}

fn finding(item: &Finding) -> String {
    let mut line = item.code.clone();
    if let Some(subject) = &item.subject {
        let _ = write!(line, " {subject}");
    }
    if let Some(value) = item.value {
        let _ = write!(line, " ({value})");
    }
    line
}

pub fn bytes(count: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = count as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{count} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn status_word(status: SpendingStatus) -> &'static str {
    match status {
        SpendingStatus::Free => "free, not limited",
        SpendingStatus::Unlimited => "paid, no limit set",
        SpendingStatus::Ok => "ok",
        SpendingStatus::Warning => "WARNING",
        SpendingStatus::LimitReached => "LIMIT REACHED",
    }
}

pub fn chain_word(state: ChainState) -> &'static str {
    match state {
        ChainState::Ok => "ok",
        ChainState::Degraded => "answers come from the weaker models",
        ChainState::Exhausted => "no model of the chain answered",
    }
}

/// One line per alias and per chain that is not fine, for the morning report.
pub fn summary_lines(report: &SpendingReport) -> Vec<String> {
    let mut lines: Vec<String> = report
        .aliases
        .iter()
        .map(|alias| {
            let tokens = alias.tokens_in + alias.tokens_out;
            match alias.limit {
                Some(limit) => format!(
                    "{}: {tokens} of {limit} tokens - {}",
                    alias.alias,
                    status_word(alias.status)
                ),
                None => format!(
                    "{}: {tokens} tokens - {}",
                    alias.alias,
                    status_word(alias.status)
                ),
            }
        })
        .collect();
    lines.extend(
        report
            .chains
            .iter()
            .filter(|chain| chain.state != ChainState::Ok)
            .map(|chain| format!("chain {}: {}", chain.alias, chain_word(chain.state))),
    );
    lines
}

/// One line per alias for the weekly report.
pub fn week_lines(weeks: &[SpendingWeek]) -> Vec<String> {
    weeks
        .iter()
        .map(|week| {
            format!(
                "{}: {} tokens, {} days at the limit, {} days near it, {} refused, {} degraded, {} exhausted",
                week.alias,
                week.tokens,
                week.days_at_limit,
                week.days_warned,
                week.refused,
                week.degraded,
                week.exhausted
            )
        })
        .collect()
}

/// The morning report as text, its times in `zone`.
pub fn morning(report: &MorningReport, zone: &TimeZone, style: Style) -> String {
    let time = |at| moment(at, zone);
    let opt_time = |at: Option<Timestamp>| at.map_or_else(|| "-".to_string(), time);
    let mut out = heading(style, &format!("Morning report, {}", time(report.at)));
    out.push_str(style.gap());
    match report.verdict {
        Verdict::Fine => out.push_str("Verdict: fine\n"),
        Verdict::Look => {
            out.push_str("Verdict: look at this\n");
            out.push_str(style.gap());
            for reason in &report.reasons {
                let _ = writeln!(out, "{}- {}", style.indent(), finding(reason));
            }
        }
    }
    let services: Vec<String> = report
        .services
        .iter()
        .map(|item| format!("{}: {}", item.service, item.state))
        .collect();
    section(&mut out, style, "Services", &services);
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
    section(&mut out, style, "Volumes", &volumes);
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
    section(&mut out, style, "Backups", &backups);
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
    section(&mut out, style, "Failures, 24 h", &failures);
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
    section(&mut out, style, "Queues", &queues);
    section(
        &mut out,
        style,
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
    section(&mut out, style, "Models, 24 h", &models);
    if let Some(spending) = &report.spending {
        section(&mut out, style, "Spending today", &summary_lines(spending));
    }
    let jobs: Vec<String> = report
        .next_jobs
        .iter()
        .map(|job| format!("{} at {}", job.name, time(job.at)))
        .collect();
    section(&mut out, style, "Next jobs", &jobs);
    out.trim_end().to_string()
}

/// The weekly report as text, its times in `zone`.
pub fn weekly(report: &WeeklyReport, zone: &TimeZone, style: Style) -> String {
    let time = |at| moment(at, zone);
    let mut out = heading(
        style,
        &format!(
            "Weekly report, {} to {} ({} days of history{})",
            time(report.week_from),
            time(report.week_to),
            report.history_days,
            if report.enough_history {
                ""
            } else {
                ", too little to compare"
            }
        ),
    );
    let observations: Vec<String> = report.observations.iter().map(finding).collect();
    section(&mut out, style, "Look at", &observations);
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
        section(&mut out, style, title, &lines);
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
        section(&mut out, style, title, &lines);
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
        section(&mut out, style, title, &lines);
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
    section(&mut out, style, "Models", &models);
    section(&mut out, style, "Spending", &week_lines(&report.spending));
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
    section(&mut out, style, "Growth", &growth);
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
    section(&mut out, style, "Disk forecast", &forecasts);
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests;
