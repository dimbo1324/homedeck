//! `/healthz` and `/readyz` of every service of the stack, and the dependency that fails.
//! From inside the stack every service on the `core` network answers; from the host only the
//! two with a published port do, and the rest are reported as not checked.

use std::time::Duration;

use serde::Deserialize;
use tokio::task::JoinSet;

use super::finding::{Finding, Group};
use super::stack::ServiceSpec;
use crate::layout::{Layout, Mode};
use crate::output::clip;

const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BODY: usize = 64 * 1024;
const REASON_WIDTH: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Dependency {
    pub(crate) name: String,
    pub(crate) ok: bool,
    pub(crate) error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Probe {
    Unreachable(String),
    Answered {
        health: u16,
        ready: Option<u16>,
        dependencies: Vec<Dependency>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ServiceProbe {
    pub(crate) service: &'static str,
    pub(crate) probe: Probe,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ServicesFacts {
    NotChecked(String),
    Known {
        probes: Vec<ServiceProbe>,
        unreachable_from_here: Vec<&'static str>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) service: &'static str,
    pub(crate) base: String,
    pub(crate) health_path: &'static str,
    pub(crate) ready_path: Option<&'static str>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    pub(crate) targets: Vec<Target>,
    pub(crate) unreachable_from_here: Vec<&'static str>,
}

/// Where each expected service can be asked from this place.
pub(crate) fn plan(mode: Mode, expected: &[&ServiceSpec], api_url: &str, agent_url: &str) -> Plan {
    let mut plan = Plan::default();
    for spec in expected {
        let Some(port) = spec.http_port else {
            continue;
        };
        let base = match mode {
            Mode::Container if spec.on_core => format!("http://{}:{port}", spec.name),
            Mode::Container => {
                plan.unreachable_from_here.push(spec.name);
                continue;
            }
            Mode::Host => match spec.name {
                "control-api" => api_url.trim_end_matches('/').to_string(),
                "agent" => agent_url.trim_end_matches('/').to_string(),
                _ => {
                    plan.unreachable_from_here.push(spec.name);
                    continue;
                }
            },
        };
        plan.targets.push(Target {
            service: spec.name,
            base,
            health_path: spec.health_path,
            ready_path: spec.ready_path,
        });
    }
    plan
}

#[derive(Deserialize)]
struct WireReadiness {
    #[serde(default)]
    checks: Vec<WireDependency>,
}

#[derive(Deserialize)]
struct WireDependency {
    name: String,
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    error: Option<String>,
}

/// The dependencies a service's `/readyz` names; nothing when the body is some other shape.
pub(crate) fn parse_dependencies(body: &[u8]) -> Vec<Dependency> {
    serde_json::from_slice::<WireReadiness>(body)
        .map(|wire| {
            wire.checks
                .into_iter()
                .map(|check| Dependency {
                    name: check.name,
                    ok: check.ok,
                    error: check.error,
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn fetch(client: &reqwest::Client, url: String) -> Result<(u16, Vec<u8>), String> {
    let response = client.get(url).send().await.map_err(|error| {
        if error.is_timeout() {
            "did not answer in time".to_string()
        } else if error.is_connect() {
            "the connection was refused or failed".to_string()
        } else {
            "the request failed".to_string()
        }
    })?;
    let status = response.status().as_u16();
    let body = response
        .bytes()
        .await
        .map_err(|_| "the answer was cut short".to_string())?;
    Ok((status, body.iter().copied().take(MAX_BODY).collect()))
}

async fn probe(client: reqwest::Client, target: Target) -> ServiceProbe {
    let health = match fetch(&client, format!("{}{}", target.base, target.health_path)).await {
        Ok((status, _)) => status,
        Err(reason) => {
            return ServiceProbe {
                service: target.service,
                probe: Probe::Unreachable(reason),
            };
        }
    };
    let (ready, dependencies) = match target.ready_path {
        None => (None, Vec::new()),
        Some(path) => match fetch(&client, format!("{}{path}", target.base)).await {
            Ok((status, body)) => (Some(status), parse_dependencies(&body)),
            Err(_) => (None, Vec::new()),
        },
    };
    ServiceProbe {
        service: target.service,
        probe: Probe::Answered {
            health,
            ready,
            dependencies,
        },
    }
}

pub(crate) async fn gather(
    layout: &Layout,
    expected: Option<&[&ServiceSpec]>,
    api_url: &str,
    agent_url: &str,
) -> ServicesFacts {
    let Some(expected) = expected else {
        return ServicesFacts::NotChecked(
            "COMPOSE_PROFILES is not known here, so which services should run is not either"
                .to_string(),
        );
    };
    let plan = plan(layout.mode, expected, api_url, agent_url);
    let Ok(client) = reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return ServicesFacts::NotChecked("cannot build an HTTP client".to_string());
    };
    let mut tasks = JoinSet::new();
    for target in plan.targets {
        tasks.spawn(probe(client.clone(), target));
    }
    let mut probes = Vec::new();
    while let Some(done) = tasks.join_next().await {
        if let Ok(probe) = done {
            probes.push(probe);
        }
    }
    probes.sort_by_key(|probe| probe.service);
    ServicesFacts::Known {
        probes,
        unreachable_from_here: plan.unreachable_from_here,
    }
}

fn dependency_fix(name: &str) -> String {
    match name {
        "postgres" | "nats" | "valkey" | "litellm" | "ollama" => format!(
            "{name} is what it waits for: docker compose ps {name}, then docker compose logs --tail 50 {name} (in server/deploy)"
        ),
        _ => format!(
            "it names {name}: look at that part first, then docker compose logs --tail 50 <service> (in server/deploy)"
        ),
    }
}

fn failing(dependencies: &[Dependency]) -> Vec<&Dependency> {
    dependencies
        .iter()
        .filter(|dependency| !dependency.ok)
        .collect()
}

fn describe(dependency: &Dependency) -> String {
    match &dependency.error {
        Some(error) if !error.is_empty() => {
            format!("{} ({})", dependency.name, clip(error, REASON_WIDTH))
        }
        _ => dependency.name.clone(),
    }
}

fn judge_probe(item: &ServiceProbe) -> Option<Finding> {
    let group = Group::Services;
    let title = format!("Service {}", item.service);
    let logs = format!(
        "docker compose logs --tail 50 {} (in server/deploy)",
        item.service
    );
    match &item.probe {
        Probe::Unreachable(reason) => Some(Finding::problem(
            "services.reachable",
            group,
            title,
            format!("does not answer: {reason}"),
            format!(
                "is it running? docker compose ps {}; then {logs}",
                item.service
            ),
        )),
        Probe::Answered { health, .. } if *health != 200 => Some(Finding::problem(
            "services.healthz",
            group,
            title,
            format!("/healthz answers HTTP {health}"),
            logs,
        )),
        Probe::Answered { ready: None, .. } => Some(Finding::warning(
            "services.readyz",
            group,
            title,
            "is alive, but /readyz did not answer",
            format!("wait a minute and run this again; if it stays so: {logs}"),
        )),
        Probe::Answered {
            ready: Some(200), ..
        } => None,
        Probe::Answered {
            ready: Some(status),
            dependencies,
            ..
        } => {
            let broken = failing(dependencies);
            Some(match broken.first() {
                Some(first) => Finding::problem(
                    "services.dependency",
                    group,
                    title,
                    format!(
                        "is alive but not ready, waiting for {}",
                        broken
                            .iter()
                            .map(|dependency| describe(dependency))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    dependency_fix(&first.name),
                ),
                None => Finding::problem(
                    "services.readyz",
                    group,
                    title,
                    format!(
                        "is alive but /readyz answers HTTP {status}, without naming a dependency"
                    ),
                    logs,
                ),
            })
        }
    }
}

pub(crate) fn judge(facts: &ServicesFacts) -> Vec<Finding> {
    let group = Group::Services;
    let (probes, unreachable) = match facts {
        ServicesFacts::NotChecked(reason) => {
            return vec![Finding::not_checked(
                "services.health",
                group,
                "Services",
                reason.clone(),
            )];
        }
        ServicesFacts::Known {
            probes,
            unreachable_from_here,
        } => (probes, unreachable_from_here),
    };
    let mut findings: Vec<Finding> = probes.iter().filter_map(judge_probe).collect();
    let ready: Vec<&str> = probes
        .iter()
        .filter(|item| {
            matches!(
                item.probe,
                Probe::Answered {
                    health: 200,
                    ready: Some(200),
                    ..
                }
            )
        })
        .map(|item| item.service)
        .collect();
    if !ready.is_empty() {
        findings.insert(
            0,
            Finding::ok(
                "services.ready",
                group,
                "Services",
                format!("{} alive and ready: {}", ready.len(), ready.join(", ")),
            ),
        );
    }
    if !unreachable.is_empty() {
        findings.push(Finding::not_checked(
            "services.unreachable",
            group,
            "Other services",
            format!(
                "{} cannot be asked from here; run: docker compose exec control-api hdctl doctor",
                unreachable.join(", ")
            ),
        ));
    }
    if probes.is_empty() && unreachable.is_empty() {
        findings.push(Finding::not_checked(
            "services.health",
            group,
            "Services",
            "the chosen profiles start no service with an HTTP port",
        ));
    }
    findings
}

#[cfg(test)]
mod tests;
