//! When the spending watch speaks: a pure decision from today's figures and what was already
//! said, so each alert is raised at most once per alias per day.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use server_common::api::{
    ALERT_CODE_MODELS_EXHAUSTED, ALERT_CODE_MODELS_RECOVERED, ALERT_CODE_SPENDING_LIMIT,
    ALERT_CODE_SPENDING_WARN, ChainState, SpendingReport, SpendingStatus,
};
use server_common::events::AlertLevel;

use crate::reports::format::percent_ru;

/// What the watch has said, kept between passes (`settings`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Memory {
    pub(crate) day: String,
    pub(crate) warned: BTreeSet<String>,
    pub(crate) limited: BTreeSet<String>,
    pub(crate) chain_told: BTreeSet<String>,
    /// Aliases whose chain was announced as running out and has not been announced as
    /// recovered; kept across days, so a recovery is said even if it is a day later.
    pub(crate) chain_open: BTreeSet<String>,
}

impl Memory {
    /// The same memory for `day`: what is told once per day is forgotten when the day changes.
    pub(crate) fn rolled(mut self, day: &str) -> Self {
        if self.day != day {
            self.day = day.to_string();
            self.warned.clear();
            self.limited.clear();
            self.chain_told.clear();
        }
        self
    }

    pub(crate) fn remember(&mut self, action: &Action) {
        match action {
            Action::Warn { alias, .. } => {
                self.warned.insert(alias.clone());
            }
            Action::Limit { alias, .. } => {
                self.warned.insert(alias.clone());
                self.limited.insert(alias.clone());
            }
            Action::ChainWorse { alias, .. } => {
                self.chain_told.insert(alias.clone());
                self.chain_open.insert(alias.clone());
            }
            Action::ChainRecovered { alias } => {
                self.chain_open.remove(alias);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    Warn {
        alias: String,
        used: i64,
        limit: u64,
        percent: f64,
    },
    Limit {
        alias: String,
        used: i64,
        limit: u64,
    },
    ChainWorse {
        alias: String,
        exhausted: bool,
    },
    ChainRecovered {
        alias: String,
    },
}

impl Action {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::Warn { .. } => ALERT_CODE_SPENDING_WARN,
            Self::Limit { .. } => ALERT_CODE_SPENDING_LIMIT,
            Self::ChainWorse { .. } => ALERT_CODE_MODELS_EXHAUSTED,
            Self::ChainRecovered { .. } => ALERT_CODE_MODELS_RECOVERED,
        }
    }

    pub(crate) fn alias(&self) -> &str {
        match self {
            Self::Warn { alias, .. }
            | Self::Limit { alias, .. }
            | Self::ChainWorse { alias, .. }
            | Self::ChainRecovered { alias } => alias,
        }
    }

    pub(crate) fn level(&self) -> AlertLevel {
        match self {
            Self::Limit { .. } => AlertLevel::Critical,
            Self::Warn { .. } | Self::ChainWorse { .. } => AlertLevel::Warning,
            Self::ChainRecovered { .. } => AlertLevel::Info,
        }
    }

    pub(crate) fn details(&self) -> serde_json::Value {
        let subject = self.alias();
        match self {
            Self::Warn {
                used,
                limit,
                percent,
                ..
            } => serde_json::json!({
                "subject": subject, "tokens": used, "limit": limit, "percent": percent
            }),
            Self::Limit { used, limit, .. } => {
                serde_json::json!({ "subject": subject, "tokens": used, "limit": limit })
            }
            Self::ChainWorse { exhausted, .. } => serde_json::json!({
                "subject": subject, "state": if *exhausted { "exhausted" } else { "degraded" }
            }),
            Self::ChainRecovered { .. } => serde_json::json!({ "subject": subject }),
        }
    }

    /// The text for the owner, in Russian like every alert the control API raises.
    pub(crate) fn text(&self) -> String {
        match self {
            Self::Warn {
                alias,
                used,
                limit,
                percent,
            } => format!(
                "Расход токенов модели «{alias}» за сегодня: {} из {} ({}). \
                 После полного лимита платные вызовы этой модели прекратятся до завтра.",
                tokens_ru(*used),
                tokens_ru(i64::try_from(*limit).unwrap_or(i64::MAX)),
                percent_ru(*percent),
            ),
            Self::Limit { alias, used, limit } => format!(
                "Дневной лимит токенов модели «{alias}» исчерпан: {} из {}. Платные вызовы \
                 остановлены до завтра: отвечает локальная или бесплатная малая модель, а если \
                 нет ни той, ни другой, шаг пропускается.",
                tokens_ru(*used),
                tokens_ru(i64::try_from(*limit).unwrap_or(i64::MAX)),
            ),
            Self::ChainWorse { alias, exhausted } if *exhausted => format!(
                "Бесплатные модели «{alias}» исчерпаны или упёрлись в лимиты запросов: \
                 ответа от них нет, пока лимиты не снимутся."
            ),
            Self::ChainWorse { alias, .. } => format!(
                "Бесплатные модели «{alias}» почти исчерпаны: ответы идут от запасных, \
                 более слабых моделей, качество может быть хуже."
            ),
            Self::ChainRecovered { alias } => {
                format!("Модель «{alias}» снова отвечает как обычно.")
            }
        }
    }
}

pub(crate) fn tokens_ru(tokens: i64) -> String {
    let digits = tokens.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push('\u{a0}');
        }
        grouped.push(digit);
    }
    if tokens < 0 {
        grouped.insert(0, '-');
    }
    grouped
}

/// The alerts due now. A limit reached before the warning was ever sent is told as the limit
/// alone; a chain that is only degraded is told once, like one that is exhausted.
pub(crate) fn decide(report: &SpendingReport, memory: &Memory) -> Vec<Action> {
    let mut due = Vec::new();
    for alias in &report.aliases {
        let (Some(limit), used) = (alias.limit, alias.tokens_in + alias.tokens_out) else {
            continue;
        };
        match alias.status {
            SpendingStatus::LimitReached if !memory.limited.contains(&alias.alias) => {
                due.push(Action::Limit {
                    alias: alias.alias.clone(),
                    used,
                    limit,
                });
            }
            SpendingStatus::Warning if !memory.warned.contains(&alias.alias) => {
                due.push(Action::Warn {
                    alias: alias.alias.clone(),
                    used,
                    limit,
                    percent: alias.percent.unwrap_or_default(),
                });
            }
            _ => {}
        }
    }
    for chain in &report.chains {
        match chain.state {
            ChainState::Exhausted | ChainState::Degraded
                if !memory.chain_told.contains(&chain.alias) =>
            {
                due.push(Action::ChainWorse {
                    alias: chain.alias.clone(),
                    exhausted: chain.state == ChainState::Exhausted,
                });
            }
            ChainState::Ok if chain.clean > 0 && memory.chain_open.contains(&chain.alias) => {
                due.push(Action::ChainRecovered {
                    alias: chain.alias.clone(),
                });
            }
            _ => {}
        }
    }
    due
}
