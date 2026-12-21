use jiff::Timestamp;
use serde::Serialize;

use super::finding::{Finding, Group, Summary, summarize};
use crate::error::CliError;
use crate::layout::Mode;
use crate::output::{clip, pretty_json, time};

const LABEL_WIDTH: usize = 11;
const DETAIL_WIDTH: usize = 160;

#[derive(Serialize)]
struct JsonReport<'a> {
    at: Timestamp,
    mode: &'static str,
    ok: bool,
    summary: Summary,
    findings: &'a [Finding],
}

pub(crate) fn json(at: Timestamp, mode: Mode, findings: &[Finding]) -> Result<String, CliError> {
    let summary = summarize(findings);
    pretty_json(&JsonReport {
        at,
        mode: mode.as_str(),
        ok: summary.problems == 0,
        summary,
        findings,
    })
}

pub(crate) fn human(at: Timestamp, mode: Mode, findings: &[Finding]) -> String {
    let mut out = format!(
        "HomeDeck doctor, {}, run on the {}",
        time(at),
        mode.as_str()
    );
    let mut current: Option<Group> = None;
    for finding in findings {
        if current != Some(finding.group) {
            current = Some(finding.group);
            out.push_str(&format!("\n\n{}", finding.group.title()));
        }
        let text = if finding.detail.is_empty() {
            finding.title.clone()
        } else {
            format!("{}: {}", finding.title, finding.detail)
        };
        out.push_str(&format!(
            "\n  {:<LABEL_WIDTH$}  {}",
            finding.status.label(),
            clip(&text, DETAIL_WIDTH)
        ));
        if let Some(fix) = &finding.fix {
            out.push_str(&format!(
                "\n  {:<LABEL_WIDTH$}  -> {}",
                "",
                clip(fix, DETAIL_WIDTH)
            ));
        }
    }
    out.push_str("\n\n");
    out.push_str(&verdict(summarize(findings)));
    out
}

fn count(number: usize, singular: &str, plural: &str) -> String {
    format!("{number} {}", if number == 1 { singular } else { plural })
}

fn verdict(summary: Summary) -> String {
    let mut parts = Vec::new();
    if summary.problems > 0 {
        parts.push(count(summary.problems, "problem", "problems"));
    }
    if summary.warnings > 0 {
        parts.push(count(summary.warnings, "warning", "warnings"));
    }
    if summary.not_checked > 0 {
        parts.push(format!("{} not checked", summary.not_checked));
    }
    parts.push(format!("{} ok", summary.ok));
    let lead = if summary.problems > 0 {
        "Needs attention"
    } else if summary.warnings > 0 {
        "Works, with warnings"
    } else {
        "Nothing wrong in what was checked"
    };
    format!("{lead}: {}.", parts.join(", "))
}

#[cfg(test)]
mod tests;
