//! Which collector events reach the owner (spec §6.12): a flood wait longer than ten
//! minutes, lost access to a chat, a full disk, history deleted for want of space, and anything about signing in. Everything
//! else stays in the log.
//!
//! A message here names a chat by its id only, never by title, and never carries text from
//! Telegram.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use homedeck_telegram::{LoginStep, RunState, ServiceEvent, ServiceStatus};
use serde_json::json;
use server_common::bus::Bus;
use server_common::events::AlertLevel;
use server_common::time::human_duration;

pub(crate) const FLOOD_ALERT_AFTER_SECONDS: u32 = 10 * 60;

const COOLDOWN_FLOOD: Duration = Duration::from_secs(30 * 60);
const COOLDOWN_NO_ACCESS: Duration = Duration::from_secs(6 * 3600);
const COOLDOWN_DISK: Duration = Duration::from_secs(6 * 3600);
/// Short: every deletion is lost history, and the guard then stays quiet until the disk fills.
const COOLDOWN_DISK_FREED: Duration = Duration::from_secs(60);
const COOLDOWN_LOGIN_REQUIRED: Duration = Duration::from_secs(6 * 3600);
const COOLDOWN_LOGIN_STEP: Duration = Duration::from_secs(60);
const MAX_REMEMBERED: usize = 1024;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Candidate {
    pub(crate) level: AlertLevel,
    pub(crate) code: &'static str,
    pub(crate) chat_id: Option<i64>,
    pub(crate) message: String,
    pub(crate) cooldown: Duration,
}

fn chat_label(chat_id: Option<i64>) -> String {
    chat_id.map_or_else(|| "the account".to_string(), |id| format!("chat {id}"))
}

/// `Telegram asked to wait 90 s…` to 90.
fn wait_seconds(message: &str) -> Option<u32> {
    let rest = message.strip_prefix("Telegram asked to wait ")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

fn notification(chat_id: Option<i64>, title: &str, message: &str) -> Option<Candidate> {
    match title {
        "flood_wait" => {
            let seconds = wait_seconds(message)?;
            (seconds > FLOOD_ALERT_AFTER_SECONDS).then(|| Candidate {
                level: AlertLevel::Warning,
                code: "flood_wait",
                chat_id,
                message: format!(
                    "Telegram asked {} to wait {}",
                    chat_label(chat_id),
                    human_duration(i64::from(seconds))
                ),
                cooldown: COOLDOWN_FLOOD,
            })
        }
        "peer_flood" => Some(Candidate {
            level: AlertLevel::Warning,
            code: "flood_wait",
            chat_id: None,
            message: "Telegram limits the account; every history download is paused".to_string(),
            cooldown: COOLDOWN_FLOOD,
        }),
        "no_access" => Some(Candidate {
            level: AlertLevel::Warning,
            code: "no_access",
            chat_id,
            message: format!(
                "The collector lost access to {}; what was collected is kept",
                chat_label(chat_id)
            ),
            cooldown: COOLDOWN_NO_ACCESS,
        }),
        "disk_backfill_stopped" => Some(Candidate {
            level: AlertLevel::Warning,
            code: "disk_high",
            chat_id: None,
            message: "The archive disk is nearly full: history downloads stopped".to_string(),
            cooldown: COOLDOWN_DISK,
        }),
        "disk_exhausted" => Some(Candidate {
            level: AlertLevel::Critical,
            code: "disk_high",
            chat_id: None,
            message: "The archive disk is full and nothing more may be deleted".to_string(),
            cooldown: COOLDOWN_DISK,
        }),
        "disk_freed" => Some(Candidate {
            level: AlertLevel::Warning,
            code: "disk_freed",
            chat_id: None,
            message: format!(
                "The archive disk was low, so the oldest collected history was deleted: {message}"
            ),
            cooldown: COOLDOWN_DISK_FREED,
        }),
        "session_revoked" => Some(Candidate {
            level: AlertLevel::Critical,
            code: "login",
            chat_id: None,
            message: "The Telegram session was revoked: sign in again".to_string(),
            cooldown: COOLDOWN_LOGIN_REQUIRED,
        }),
        _ => None,
    }
}

fn login(step: LoginStep, problem: Option<&str>) -> Option<Candidate> {
    match (problem, step) {
        (Some(problem), _) => Some(Candidate {
            level: AlertLevel::Warning,
            code: "login",
            chat_id: None,
            message: format!("Telegram sign-in problem: {problem}"),
            cooldown: COOLDOWN_LOGIN_STEP,
        }),
        (None, LoginStep::Authorized) => Some(Candidate {
            level: AlertLevel::Info,
            code: "login",
            chat_id: None,
            message: "Signed in to Telegram; collection starts".to_string(),
            cooldown: COOLDOWN_LOGIN_STEP,
        }),
        (None, LoginStep::NeedPhone) => Some(Candidate {
            level: AlertLevel::Warning,
            code: "login",
            chat_id: None,
            message: "Signed out of Telegram; collection is stopped until you sign in again"
                .to_string(),
            cooldown: COOLDOWN_LOGIN_STEP,
        }),
        _ => None,
    }
}

/// The alert an event deserves, if any.
pub(crate) fn classify(event: &ServiceEvent) -> Option<Candidate> {
    match event {
        ServiceEvent::Notification {
            chat_id,
            title,
            message,
            ..
        } => notification(*chat_id, title, message),
        ServiceEvent::Login { step, problem } => login(*step, *problem),
        _ => None,
    }
}

/// Alerts that come from the shape of the status rather than from one event.
#[derive(Default)]
pub(crate) struct StatusWatch {
    previous: Option<RunState>,
}

impl StatusWatch {
    pub(crate) fn observe(&mut self, status: &ServiceStatus) -> Vec<Candidate> {
        let mut found = Vec::new();
        if status.state == RunState::NeedLogin && self.previous != Some(RunState::NeedLogin) {
            found.push(Candidate {
                level: AlertLevel::Warning,
                code: "login",
                chat_id: None,
                message: "Telegram sign-in is required: run `hdctl telegram login`".to_string(),
                cooldown: COOLDOWN_LOGIN_REQUIRED,
            });
        }
        if let Some(disk) = &status.disk
            && disk.free_bytes < disk.low_bytes
        {
            found.push(Candidate {
                level: AlertLevel::Warning,
                code: "disk_high",
                chat_id: None,
                message: "Free space on the archive disk is below the low watermark".to_string(),
                cooldown: COOLDOWN_DISK,
            });
        }
        if self.previous != Some(status.state) {
            tracing::info!(
                from = self.previous.map_or("none", RunState::as_str),
                to = status.state.as_str(),
                "collector state changed"
            );
        }
        self.previous = Some(status.state);
        found
    }
}

/// Remembers when each (code, chat) alert last went out.
#[derive(Default)]
pub(crate) struct Cooldowns {
    sent: Mutex<HashMap<(&'static str, Option<i64>), Instant>>,
}

impl Cooldowns {
    /// Whether the candidate may go out at `now`; if so, it is remembered as sent.
    pub(crate) fn allow(&self, candidate: &Candidate, now: Instant) -> bool {
        let mut sent = self
            .sent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let key = (candidate.code, candidate.chat_id);
        if sent
            .get(&key)
            .is_some_and(|at| now.duration_since(*at) < candidate.cooldown)
        {
            return false;
        }
        if sent.len() >= MAX_REMEMBERED {
            sent.retain(|_, at| now.duration_since(*at) < COOLDOWN_NO_ACCESS);
        }
        sent.insert(key, now);
        true
    }
}

pub(crate) struct Alerts {
    bus: Bus,
    cooldowns: Cooldowns,
}

impl Alerts {
    pub(crate) fn new(bus: Bus) -> Self {
        Self {
            bus,
            cooldowns: Cooldowns::default(),
        }
    }

    pub(crate) async fn raise(&self, candidate: Candidate) {
        if !self.cooldowns.allow(&candidate, Instant::now()) {
            tracing::debug!(alert = candidate.code, "alert suppressed by its cooldown");
            return;
        }
        let details = json!({ "chat_id": candidate.chat_id });
        if let Err(error) = self
            .bus
            .alert(candidate.level, candidate.code, candidate.message, details)
            .await
        {
            tracing::warn!(alert = candidate.code, %error, "could not raise an alert");
        }
    }
}

#[cfg(test)]
mod tests;
