//! What to say about the secrets, from what was found and what was said before. Pure: the
//! caller fetches the verdicts and sends the alerts, and only a sent alert is remembered, so a
//! failed delivery is tried again tomorrow.

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use server_common::events::AlertLevel;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Verdict {
    Valid,
    Rejected,
    NotSet,
    #[default]
    Unknown,
}

impl Verdict {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Rejected => "rejected",
            Self::NotSet => "not_set",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Entry {
    pub(crate) verdict: Verdict,
    pub(crate) since: Option<String>,
    pub(crate) alerted: bool,
    /// It was accepted at least once. Only such a secret can stop working: a provider also calls
    /// an empty key "invalid", and the owner may leave a provider they do not use empty.
    pub(crate) worked: bool,
    pub(crate) expiry_date: Option<String>,
    /// 0 nothing said, 1 warned ahead of the date, 2 told it has expired.
    pub(crate) expiry_stage: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) struct Memory(pub(crate) BTreeMap<String, Entry>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    Invalid {
        name: String,
    },
    Recovered {
        name: String,
    },
    ExpiringSoon {
        name: String,
        days_left: i64,
        date: Date,
    },
    Expired {
        name: String,
        date: Date,
    },
}

impl Action {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Invalid { name }
            | Self::Recovered { name }
            | Self::ExpiringSoon { name, .. }
            | Self::Expired { name, .. } => name,
        }
    }

    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Invalid { .. } => "secret_invalid",
            Self::Recovered { .. } => "secret_recovered",
            Self::ExpiringSoon { .. } | Self::Expired { .. } => "secret_expiring",
        }
    }

    pub(crate) fn level(&self) -> AlertLevel {
        match self {
            Self::Invalid { .. } | Self::Expired { .. } => AlertLevel::Warning,
            Self::Recovered { .. } | Self::ExpiringSoon { .. } => AlertLevel::Info,
        }
    }

    pub(crate) fn text(&self) -> String {
        match self {
            Self::Invalid { name } => format!(
                "Секрет «{name}» больше не принимается: замените его (файл в папке секретов) \
                 и перезапустите сервис, который его читает."
            ),
            Self::Recovered { name } => format!("Секрет «{name}» снова работает."),
            Self::ExpiringSoon {
                name,
                days_left,
                date,
            } => format!(
                "Секрет «{name}» истекает {date} (через {days_left} дн.): выпустите новый заранее."
            ),
            Self::Expired { name, date } => {
                format!("Срок секрета «{name}» вышел {date}: замените его.")
            }
        }
    }

    pub(crate) fn details(&self) -> Value {
        json!({ "subject": self.name(), "secret": self.name() })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Finding {
    pub(crate) name: String,
    pub(crate) verdict: Verdict,
}

pub(crate) fn decide(
    memory: &Memory,
    findings: &[Finding],
    today: Date,
    expiries: &BTreeMap<String, Date>,
    warn_days: u32,
) -> Vec<Action> {
    let mut due = Vec::new();
    for finding in findings {
        let (alerted, worked) = memory
            .0
            .get(&finding.name)
            .map_or((false, false), |entry| (entry.alerted, entry.worked));
        match finding.verdict {
            Verdict::Rejected if worked && !alerted => due.push(Action::Invalid {
                name: finding.name.clone(),
            }),
            Verdict::Valid if alerted => due.push(Action::Recovered {
                name: finding.name.clone(),
            }),
            _ => {}
        }
    }
    for (name, date) in expiries {
        let entry = memory.0.get(name).cloned().unwrap_or_default();
        let stage = if entry.expiry_date.as_deref() == Some(date.to_string().as_str()) {
            entry.expiry_stage
        } else {
            0
        };
        let days_left = i64::from((*date - today).get_days());
        if days_left <= 0 {
            if stage < 2 {
                due.push(Action::Expired {
                    name: name.clone(),
                    date: *date,
                });
            }
        } else if days_left <= i64::from(warn_days) && stage < 1 {
            due.push(Action::ExpiringSoon {
                name: name.clone(),
                days_left,
                date: *date,
            });
        }
    }
    due
}

impl Memory {
    pub(crate) fn observe(&mut self, finding: &Finding, now: &str) {
        let entry = self.0.entry(finding.name.clone()).or_default();
        entry.worked |= finding.verdict == Verdict::Valid;
        if entry.verdict != finding.verdict || entry.since.is_none() {
            entry.verdict = finding.verdict;
            entry.since = Some(now.to_string());
        }
    }

    pub(crate) fn remember(&mut self, action: &Action) {
        let entry = self.0.entry(action.name().to_string()).or_default();
        match action {
            Action::Invalid { .. } => entry.alerted = true,
            Action::Recovered { .. } => entry.alerted = false,
            Action::ExpiringSoon { date, .. } | Action::Expired { date, .. } => {
                let text = date.to_string();
                if entry.expiry_date.as_deref() != Some(text.as_str()) {
                    entry.expiry_date = Some(text);
                    entry.expiry_stage = 0;
                }
                let stage = if matches!(action, Action::Expired { .. }) {
                    2
                } else {
                    1
                };
                entry.expiry_stage = entry.expiry_stage.max(stage);
            }
        }
    }
}

#[cfg(test)]
mod tests;
