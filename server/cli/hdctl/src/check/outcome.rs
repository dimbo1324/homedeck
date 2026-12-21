//! What each step of the check came to, and the one sentence they add up to: "all works", or
//! exactly where it broke and what to do.

use jiff::Timestamp;
use serde::Serialize;

use crate::error::CliError;
use crate::output::{clip, pretty_json, time};

const LABEL_WIDTH: usize = 8;
const DETAIL_WIDTH: usize = 150;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    Passed(String),
    Skipped(String),
    Failed { what: String, fix: String },
    NotRun(String),
}

impl Outcome {
    pub(crate) fn failed(what: impl Into<String>, fix: impl Into<String>) -> Self {
        Self::Failed {
            what: what.into(),
            fix: fix.into(),
        }
    }

    pub(crate) fn is_failure(&self) -> bool {
        matches!(self, Self::Failed { .. })
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Passed(_) => "ok",
            Self::Skipped(_) => "skipped",
            Self::Failed { .. } => "failed",
            Self::NotRun(_) => "not run",
        }
    }

    fn status(&self) -> &'static str {
        match self {
            Self::Passed(_) => "ok",
            Self::Skipped(_) => "skipped",
            Self::Failed { .. } => "failed",
            Self::NotRun(_) => "not_run",
        }
    }

    fn detail(&self) -> &str {
        match self {
            Self::Passed(text) | Self::Skipped(text) | Self::NotRun(text) => text,
            Self::Failed { what, .. } => what,
        }
    }

    fn fix(&self) -> Option<&str> {
        match self {
            Self::Failed { fix, .. } => Some(fix),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    pub(crate) title: String,
    pub(crate) outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Verdict {
    AllWorks {
        skipped: Vec<(String, String)>,
    },
    Broke {
        step: String,
        what: String,
        fix: String,
    },
}

pub(crate) fn verdict(steps: &[Step]) -> Verdict {
    if let Some(Step {
        title,
        outcome: Outcome::Failed { what, fix },
    }) = steps.iter().find(|step| step.outcome.is_failure())
    {
        return Verdict::Broke {
            step: title.clone(),
            what: what.clone(),
            fix: fix.clone(),
        };
    }
    Verdict::AllWorks {
        skipped: steps
            .iter()
            .filter_map(|step| match &step.outcome {
                Outcome::Skipped(reason) => Some((step.title.clone(), reason.clone())),
                _ => None,
            })
            .collect(),
    }
}

pub(crate) fn sentence(verdict: &Verdict) -> String {
    match verdict {
        Verdict::AllWorks { skipped } if skipped.is_empty() => "All works.".to_string(),
        Verdict::AllWorks { skipped } => format!(
            "All works. Skipped, which is not a failure: {}.",
            skipped
                .iter()
                .map(|(step, reason)| format!("{step} ({reason})"))
                .collect::<Vec<_>>()
                .join("; ")
        ),
        Verdict::Broke { step, what, fix } => {
            format!("It broke at \"{step}\": {what}\nWhat to do: {fix}")
        }
    }
}

pub(crate) fn human(at: Timestamp, steps: &[Step]) -> String {
    let title_width = steps
        .iter()
        .map(|step| step.title.chars().count())
        .max()
        .unwrap_or(0);
    let mut out = format!("HomeDeck check, {}\n", time(at));
    for step in steps {
        out.push_str(&format!(
            "\n  {:<LABEL_WIDTH$}  {:<title_width$}  {}",
            step.outcome.label(),
            step.title,
            clip(step.outcome.detail(), DETAIL_WIDTH)
        ));
        if let Some(fix) = step.outcome.fix() {
            out.push_str(&format!(
                "\n  {:<LABEL_WIDTH$}  {:<title_width$}  -> {}",
                "",
                "",
                clip(fix, DETAIL_WIDTH)
            ));
        }
    }
    out.push_str("\n\n");
    out.push_str(&sentence(&verdict(steps)));
    out
}

#[derive(Serialize)]
struct JsonStep<'a> {
    title: &'a str,
    status: &'static str,
    detail: &'a str,
    fix: Option<&'a str>,
}

#[derive(Serialize)]
struct JsonReport<'a> {
    at: Timestamp,
    ok: bool,
    verdict: &'static str,
    broke_at: Option<&'a str>,
    summary: String,
    steps: Vec<JsonStep<'a>>,
}

pub(crate) fn json(at: Timestamp, steps: &[Step]) -> Result<String, CliError> {
    let verdict = verdict(steps);
    let (ok, name, broke_at) = match &verdict {
        Verdict::AllWorks { .. } => (true, "all_works", None),
        Verdict::Broke { step, .. } => (false, "broke", Some(step.as_str())),
    };
    pretty_json(&JsonReport {
        at,
        ok,
        verdict: name,
        broke_at,
        summary: sentence(&verdict),
        steps: steps
            .iter()
            .map(|step| JsonStep {
                title: &step.title,
                status: step.outcome.status(),
                detail: step.outcome.detail(),
                fix: step.outcome.fix(),
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests;
