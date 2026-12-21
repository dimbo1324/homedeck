//! The clock of this machine against the stack's (the `Date` of the control API's answer, in
//! the same virtual machine as every container), and the time zone of `server.toml` against
//! the machine's. A clock that jumped after the laptop slept breaks Telegram's sign-in and
//! every schedule without any service saying so.

use std::time::{Duration, Instant};

use jiff::Timestamp;
use jiff::fmt::rfc2822::DateTimeParser;
use jiff::tz::TimeZone;
use reqwest::header::DATE;

use super::finding::{Finding, Group};
use super::setup::ConfigFact;
use crate::layout::Mode;

pub(crate) const WARN_SKEW_S: i64 = 5;
pub(crate) const PROBLEM_SKEW_S: i64 = 30;
const TIMEOUT: Duration = Duration::from_secs(5);

static HTTP_DATE: DateTimeParser = DateTimeParser::new();

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SkewFact {
    NotChecked(String),
    Measured { skew_s: i64, round_trip_ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OwnerZone {
    NotChecked(String),
    Valid(String),
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClockFacts {
    pub(crate) skew: SkewFact,
    pub(crate) system_zone: Option<String>,
    pub(crate) owner_zone: OwnerZone,
}

/// How far the stack's clock is ahead of ours (negative: behind), in whole seconds, from the
/// `Date` header and the moments the request left and the answer came back.
pub(crate) fn skew_seconds(date: &str, sent: Timestamp, received: Timestamp) -> Option<i64> {
    let served = HTTP_DATE.parse_timestamp(date).ok()?;
    let midpoint = sent.as_millisecond() + (received.as_millisecond() - sent.as_millisecond()) / 2;
    let difference_ms = served.as_millisecond() - midpoint;
    Some(difference_ms.saturating_add(500).div_euclid(1000))
}

pub(crate) async fn gather_skew(mode: Mode, api_url: &str) -> SkewFact {
    if mode == Mode::Container {
        return SkewFact::NotChecked(
            "a container shares the stack's clock, so it proves nothing; run hdctl doctor on the host"
                .to_string(),
        );
    }
    let Ok(client) = reqwest::Client::builder().timeout(TIMEOUT).build() else {
        return SkewFact::NotChecked("cannot build an HTTP client".to_string());
    };
    let url = format!("{}/healthz", api_url.trim_end_matches('/'));
    let sent = Timestamp::now();
    let started = Instant::now();
    let response = match client.get(url).send().await {
        Ok(response) => response,
        Err(_) => {
            return SkewFact::NotChecked("the control API does not answer".to_string());
        }
    };
    let received = Timestamp::now();
    let round_trip_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let skew = response
        .headers()
        .get(DATE)
        .and_then(|value| value.to_str().ok())
        .and_then(|date| skew_seconds(date, sent, received));
    match skew {
        Some(skew_s) => SkewFact::Measured {
            skew_s,
            round_trip_ms,
        },
        None => SkewFact::NotChecked("the answer carries no readable Date".to_string()),
    }
}

pub(crate) fn gather_zones(config: &ConfigFact) -> (Option<String>, OwnerZone) {
    let system = TimeZone::system().iana_name().map(str::to_string);
    let owner = match config {
        ConfigFact::Loaded(config) => {
            let name = config.owner.timezone.clone();
            match TimeZone::get(&name) {
                Ok(_) => OwnerZone::Valid(name),
                Err(_) => OwnerZone::Invalid(name),
            }
        }
        ConfigFact::NotChecked(reason) => OwnerZone::NotChecked(reason.clone()),
        ConfigFact::Missing(_) | ConfigFact::Failed(_) => {
            OwnerZone::NotChecked("server.toml does not load, see Setup".to_string())
        }
    };
    (system, owner)
}

pub(crate) async fn gather(mode: Mode, api_url: &str, config: &ConfigFact) -> ClockFacts {
    let (system_zone, owner_zone) = gather_zones(config);
    ClockFacts {
        skew: gather_skew(mode, api_url).await,
        system_zone,
        owner_zone,
    }
}

const SKEW_FIX: &str = "on Windows: w32tm /resync (as administrator); restart Docker Desktop (or wsl --shutdown) so its machine takes the clock again";

fn judge_skew(skew: &SkewFact) -> Finding {
    let group = Group::Clock;
    match skew {
        SkewFact::NotChecked(reason) => {
            Finding::not_checked("clock.skew", group, "Clock", reason.clone())
        }
        SkewFact::Measured {
            skew_s,
            round_trip_ms,
        } => {
            let size = skew_s.abs();
            let detail = format!(
                "the stack's clock is {size} s {} ours (one answer took {round_trip_ms} ms, the clock is read to a second)",
                if *skew_s >= 0 { "ahead of" } else { "behind" }
            );
            if size >= PROBLEM_SKEW_S {
                Finding::problem("clock.skew", group, "Clock skew", detail, SKEW_FIX)
            } else if size >= WARN_SKEW_S {
                Finding::warning("clock.skew", group, "Clock skew", detail, SKEW_FIX)
            } else {
                Finding::ok(
                    "clock.skew",
                    group,
                    "Clock",
                    format!("within {WARN_SKEW_S} s of the stack's"),
                )
            }
        }
    }
}

fn judge_zone(system: Option<&str>, owner: &OwnerZone) -> Finding {
    let group = Group::Clock;
    match owner {
        OwnerZone::NotChecked(reason) => {
            Finding::not_checked("clock.zone", group, "Time zone", reason.clone())
        }
        OwnerZone::Invalid(name) => Finding::problem(
            "clock.zone",
            group,
            "Time zone of server.toml",
            format!("owner.timezone is {name:?}, which is not a zone this program knows"),
            "use an IANA name such as America/Montevideo, then docker compose up -d bot control-api",
        ),
        OwnerZone::Valid(name) => match system {
            Some(machine) if machine != name => Finding::ok(
                "clock.zone",
                group,
                "Time zone",
                format!(
                    "schedules and digests use {name}; this machine is on {machine}, which is fine: the two are independent"
                ),
            ),
            _ => Finding::ok(
                "clock.zone",
                group,
                "Time zone",
                format!("schedules and digests use {name}"),
            ),
        },
    }
}

pub(crate) fn judge(facts: &ClockFacts) -> Vec<Finding> {
    vec![
        judge_skew(&facts.skew),
        judge_zone(facts.system_zone.as_deref(), &facts.owner_zone),
    ]
}

#[cfg(test)]
mod tests;
