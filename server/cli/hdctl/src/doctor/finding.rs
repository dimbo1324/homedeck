use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Status {
    Ok,
    Warning,
    Problem,
    NotChecked,
}

impl Status {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warning => "warning",
            Self::Problem => "problem",
            Self::NotChecked => "not checked",
        }
    }
}

/// The order the groups are printed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Group {
    Docker,
    Setup,
    Secrets,
    Models,
    Disk,
    Ports,
    Access,
    Services,
    ModelCalls,
    Clock,
}

impl Group {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Docker => "Docker",
            Self::Setup => "Setup",
            Self::Secrets => "Secrets",
            Self::Models => "Model files",
            Self::Disk => "Disk space",
            Self::Ports => "Ports",
            Self::Access => "API access",
            Self::Services => "Services",
            Self::ModelCalls => "Model calls",
            Self::Clock => "Clock",
        }
    }
}

/// One result. A warning or a problem cannot be built without its one-sentence fix, and no
/// constructor takes a secret's content or length.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Finding {
    pub(crate) check: &'static str,
    pub(crate) group: Group,
    pub(crate) status: Status,
    pub(crate) title: String,
    pub(crate) detail: String,
    pub(crate) fix: Option<String>,
}

impl Finding {
    fn build(
        check: &'static str,
        group: Group,
        status: Status,
        title: impl Into<String>,
        detail: impl Into<String>,
        fix: Option<String>,
    ) -> Self {
        Self {
            check,
            group,
            status,
            title: title.into(),
            detail: detail.into(),
            fix,
        }
    }

    pub(crate) fn ok(
        check: &'static str,
        group: Group,
        title: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self::build(check, group, Status::Ok, title, detail, None)
    }

    pub(crate) fn warning(
        check: &'static str,
        group: Group,
        title: impl Into<String>,
        detail: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self::build(
            check,
            group,
            Status::Warning,
            title,
            detail,
            Some(fix.into()),
        )
    }

    pub(crate) fn problem(
        check: &'static str,
        group: Group,
        title: impl Into<String>,
        detail: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
        Self::build(
            check,
            group,
            Status::Problem,
            title,
            detail,
            Some(fix.into()),
        )
    }

    pub(crate) fn not_checked(
        check: &'static str,
        group: Group,
        title: impl Into<String>,
        why: impl Into<String>,
    ) -> Self {
        Self::build(check, group, Status::NotChecked, title, why, None)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub(crate) struct Summary {
    pub(crate) ok: usize,
    pub(crate) warnings: usize,
    pub(crate) problems: usize,
    pub(crate) not_checked: usize,
}

pub(crate) fn summarize(findings: &[Finding]) -> Summary {
    let mut summary = Summary::default();
    for finding in findings {
        match finding.status {
            Status::Ok => summary.ok += 1,
            Status::Warning => summary.warnings += 1,
            Status::Problem => summary.problems += 1,
            Status::NotChecked => summary.not_checked += 1,
        }
    }
    summary
}

/// Groups in print order; inside a group the order the checks produced them in.
pub(crate) fn sorted(mut findings: Vec<Finding>) -> Vec<Finding> {
    findings.sort_by_key(|finding| finding.group);
    findings
}

#[cfg(test)]
mod tests;
