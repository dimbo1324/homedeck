use std::fmt::Write as _;

use server_common::api::{ChainState, SpendingReport, SpendingStatus, SpendingWeek};

use super::Context;
use crate::error::CliError;

pub(crate) async fn run(context: &Context) -> Result<(), CliError> {
    let value = context.client.get(&["v1", "spending"], &[]).await?;
    context.show(value, |report: SpendingReport| render(&report))
}

fn status_word(status: SpendingStatus) -> &'static str {
    match status {
        SpendingStatus::Free => "free, not limited",
        SpendingStatus::Unlimited => "paid, no limit set",
        SpendingStatus::Ok => "ok",
        SpendingStatus::Warning => "WARNING",
        SpendingStatus::LimitReached => "LIMIT REACHED",
    }
}

fn chain_word(state: ChainState) -> &'static str {
    match state {
        ChainState::Ok => "ok",
        ChainState::Degraded => "answers come from the weaker models",
        ChainState::Exhausted => "no model of the chain answered",
    }
}

/// One line per alias and per chain that is not fine, for the morning report.
pub(crate) fn summary_lines(report: &SpendingReport) -> Vec<String> {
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
pub(crate) fn week_lines(weeks: &[SpendingWeek]) -> Vec<String> {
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

pub(crate) fn render(report: &SpendingReport) -> String {
    let mut out = format!(
        "Model spending on {} ({}), warning at {}% of a limit\n",
        report.day, report.zone, report.warn_percent
    );
    if report.aliases.is_empty() {
        out.push_str("\nNo model was called today.\n");
    }
    for alias in &report.aliases {
        let tokens = alias.tokens_in + alias.tokens_out;
        let mut line = format!("\n{}: {tokens} tokens", alias.alias);
        if let (Some(limit), Some(percent)) = (alias.limit, alias.percent) {
            let _ = write!(line, " of {limit} ({percent:.1}%)");
        }
        let _ = write!(line, " - {}", status_word(alias.status));
        let _ = writeln!(line);
        let _ = writeln!(
            line,
            "  {} calls ({} in, {} out), {} refused",
            alias.calls, alias.tokens_in, alias.tokens_out, alias.refused
        );
        if alias.estimated_calls > 0 {
            let _ = writeln!(
                line,
                "  {} replies carried no usage and were estimated ({} tokens)",
                alias.estimated_calls, alias.estimated_tokens
            );
        }
        for model in &alias.models {
            let name = if model.model.is_empty() {
                "(unnamed)"
            } else {
                model.model.as_str()
            };
            let _ = writeln!(
                line,
                "  {name}: {} calls, {} tokens",
                model.calls, model.tokens
            );
        }
        out.push_str(&line);
    }
    if !report.chains.is_empty() {
        out.push_str("\nModel chains\n");
        for chain in &report.chains {
            let _ = writeln!(
                out,
                "  {}: {} ({} clean, {} degraded, {} exhausted)",
                chain.alias,
                chain_word(chain.state),
                chain.clean,
                chain.degraded,
                chain.exhausted
            );
        }
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests;
