//! Docker answers, and the stack's containers run and are healthy.

use serde_json::Value;

use super::docker_api::Endpoint;
use super::finding::{Finding, Group};
use super::stack::ServiceSpec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Health {
    NoCheck,
    Starting,
    Healthy,
    Unhealthy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Container {
    pub(crate) service: String,
    pub(crate) state: String,
    pub(crate) health: Health,
    pub(crate) published: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DockerUp {
    pub(crate) version: String,
    pub(crate) api_version: String,
    pub(crate) containers: Result<Vec<Container>, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DockerFacts {
    NotChecked(String),
    Down(String),
    Up(DockerUp),
}

impl DockerFacts {
    pub(crate) fn containers(&self) -> Option<&[Container]> {
        match self {
            Self::Up(up) => up.containers.as_deref().ok(),
            _ => None,
        }
    }
}

/// A container reaches Docker only through the socket proxy of the `ops` profile, which may
/// simply not run: that is a gap in what can be seen, not a stopped Docker.
pub(crate) fn seen_from_container(facts: DockerFacts) -> DockerFacts {
    match facts {
        DockerFacts::Down(reason) => DockerFacts::NotChecked(format!(
            "the Docker socket proxy does not answer ({reason}); it runs with the ops profile only; run hdctl doctor on the host to see Docker"
        )),
        other => other,
    }
}

pub(crate) async fn gather(
    endpoint: Option<&Endpoint>,
    project: &str,
    no_endpoint: &str,
) -> DockerFacts {
    let Some(endpoint) = endpoint else {
        return DockerFacts::NotChecked(no_endpoint.to_string());
    };
    let version = match endpoint.get_json("/version").await {
        Ok(version) => version,
        Err(reason) => return DockerFacts::Down(reason),
    };
    let text = |key: &str| {
        version
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string()
    };
    let containers = endpoint
        .get_json("/containers/json?all=true")
        .await
        .map(|list| containers_from_json(&list, project));
    DockerFacts::Up(DockerUp {
        version: text("Version"),
        api_version: text("ApiVersion"),
        containers,
    })
}

/// The containers `docker compose` made for `project`, from `GET /containers/json`.
pub(crate) fn containers_from_json(list: &Value, project: &str) -> Vec<Container> {
    let Some(items) = list.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let labels = item.get("Labels")?;
            if labels.get("com.docker.compose.project")?.as_str()? != project {
                return None;
            }
            let service = labels
                .get("com.docker.compose.service")?
                .as_str()?
                .to_string();
            let state = item.get("State")?.as_str()?.to_string();
            let status = item.get("Status").and_then(Value::as_str).unwrap_or("");
            let published = item
                .get("Ports")
                .and_then(Value::as_array)
                .map(|ports| {
                    ports
                        .iter()
                        .filter_map(|port| port.get("PublicPort")?.as_u64())
                        .filter_map(|port| u16::try_from(port).ok())
                        .collect::<Vec<u16>>()
                })
                .unwrap_or_default();
            Some(Container {
                service,
                state,
                health: health_of(status),
                published,
            })
        })
        .collect()
}

fn health_of(status: &str) -> Health {
    if status.contains("(unhealthy)") {
        Health::Unhealthy
    } else if status.contains("(healthy)") {
        Health::Healthy
    } else if status.contains("(health: starting)") {
        Health::Starting
    } else {
        Health::NoCheck
    }
}

pub(crate) fn judge(facts: &DockerFacts, expected: Option<&[&ServiceSpec]>) -> Vec<Finding> {
    match facts {
        DockerFacts::NotChecked(reason) => vec![Finding::not_checked(
            "docker.answers",
            Group::Docker,
            "Docker",
            reason.clone(),
        )],
        DockerFacts::Down(reason) => vec![Finding::problem(
            "docker.answers",
            Group::Docker,
            "Docker does not answer",
            reason.clone(),
            "start Docker (Docker Desktop on Windows), wait until it says it is running, and run this again",
        )],
        DockerFacts::Up(up) => {
            let mut findings = vec![Finding::ok(
                "docker.answers",
                Group::Docker,
                "Docker answers",
                format!("version {}, API {}", up.version, up.api_version),
            )];
            match &up.containers {
                Ok(list) => findings.extend(judge_containers(list, expected)),
                Err(reason) => findings.push(Finding::not_checked(
                    "docker.containers",
                    Group::Docker,
                    "Containers",
                    format!("the list was refused: {reason}"),
                )),
            }
            findings
        }
    }
}

fn logs_fix(service: &str) -> String {
    format!("look at why: docker compose logs --tail 50 {service} (in server/deploy)")
}

fn judge_containers(list: &[Container], expected: Option<&[&ServiceSpec]>) -> Vec<Finding> {
    let mut names: Vec<&str> = match expected {
        Some(specs) => specs.iter().map(|spec| spec.name).collect(),
        None => list
            .iter()
            .map(|container| container.service.as_str())
            .collect(),
    };
    names.sort_unstable();
    names.dedup();
    if names.is_empty() {
        return vec![Finding::problem(
            "docker.containers",
            Group::Docker,
            "Containers",
            "none of the stack's containers exist",
            "start the stack: docker compose up -d --build (in server/deploy)",
        )];
    }
    let mut findings = Vec::new();
    let mut healthy = 0;
    for name in &names {
        let Some(container) = list.iter().find(|container| container.service == *name) else {
            findings.push(Finding::problem(
                "docker.container",
                Group::Docker,
                format!("Container {name}"),
                "does not exist",
                format!("create and start it: docker compose up -d {name} (in server/deploy)"),
            ));
            continue;
        };
        if container.state != "running" {
            findings.push(Finding::problem(
                "docker.container",
                Group::Docker,
                format!("Container {name}"),
                format!("is {}", container.state),
                logs_fix(name),
            ));
            continue;
        }
        match container.health {
            Health::Unhealthy => findings.push(Finding::problem(
                "docker.container",
                Group::Docker,
                format!("Container {name}"),
                "is unhealthy",
                logs_fix(name),
            )),
            Health::Starting => findings.push(Finding::warning(
                "docker.container",
                Group::Docker,
                format!("Container {name}"),
                "is still starting",
                format!(
                    "wait a minute and run this again; if it stays so: {}",
                    logs_fix(name)
                ),
            )),
            Health::Healthy | Health::NoCheck => healthy += 1,
        }
    }
    if healthy > 0 {
        findings.insert(
            0,
            Finding::ok(
                "docker.containers",
                Group::Docker,
                "Containers",
                format!("{healthy} of {} running and not unhealthy", names.len()),
            ),
        );
    }
    findings
}

#[cfg(test)]
mod tests;
