//! The ports the stack publishes on the host: free, or held by our own containers.

use std::collections::BTreeSet;

use super::docker::DockerFacts;
use super::finding::{Finding, Group};
use super::stack::ServiceSpec;
use crate::layout::{Layout, Mode};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listener {
    pub(crate) port: u16,
    pub(crate) process: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PortFacts {
    NotChecked(String),
    Known {
        listeners: Vec<Listener>,
        ours: Option<BTreeSet<u16>>,
        expected: Vec<(u16, &'static str)>,
    },
}

pub(crate) async fn gather(
    layout: &Layout,
    expected: &[&ServiceSpec],
    docker: &DockerFacts,
) -> PortFacts {
    if layout.mode == Mode::Container {
        return PortFacts::NotChecked(
            "the host's sockets are not visible from a container; run hdctl doctor on the host"
                .to_string(),
        );
    }
    let wanted: Vec<(u16, &'static str)> = expected
        .iter()
        .filter_map(|spec| spec.published.map(|port| (port, spec.name)))
        .collect();
    let listed = match tokio::task::spawn_blocking(homedeck_system::list_ports).await {
        Ok(Ok(list)) => list,
        Ok(Err(error)) => {
            return PortFacts::NotChecked(format!("the sockets cannot be listed: {error}"));
        }
        Err(_) => return PortFacts::NotChecked("the socket listing did not finish".to_string()),
    };
    let listeners = listed
        .into_iter()
        .filter(|port| {
            port.protocol == homedeck_system::Protocol::Tcp
                && port.state.as_deref() == Some("LISTEN")
        })
        .map(|port| Listener {
            port: port.local_port,
            process: port.process_name,
        })
        .collect();
    let ours = docker.containers().map(|containers| {
        containers
            .iter()
            .flat_map(|container| container.published.iter().copied())
            .collect()
    });
    PortFacts::Known {
        listeners,
        ours,
        expected: wanted,
    }
}

pub(crate) fn judge(facts: &PortFacts) -> Vec<Finding> {
    let group = Group::Ports;
    let (listeners, ours, expected) = match facts {
        PortFacts::Known {
            listeners,
            ours,
            expected,
        } => (listeners, ours, expected),
        PortFacts::NotChecked(reason) => {
            return vec![Finding::not_checked(
                "ports.published",
                group,
                "Published ports",
                reason.clone(),
            )];
        }
    };
    let mut findings = Vec::new();
    let mut fine = Vec::new();
    for (port, service) in expected {
        let holders: Vec<&Listener> = listeners
            .iter()
            .filter(|listener| listener.port == *port)
            .collect();
        if holders.is_empty() {
            fine.push(port.to_string());
            continue;
        }
        let names = {
            let mut names: Vec<&str> = holders
                .iter()
                .filter_map(|listener| listener.process.as_deref())
                .collect();
            names.sort_unstable();
            names.dedup();
            if names.is_empty() {
                "another program".to_string()
            } else {
                names.join(", ")
            }
        };
        match ours {
            Some(published) if published.contains(port) => fine.push(port.to_string()),
            Some(_) => findings.push(Finding::problem(
                "ports.published",
                group,
                format!("Port {port} ({service})"),
                format!("is held by {names}, not by this stack"),
                format!("stop that program, or publish {service} on another port in compose.yaml"),
            )),
            None => findings.push(Finding::warning(
                "ports.published",
                group,
                format!("Port {port} ({service})"),
                format!("is held by {names}, and Docker did not say whether it is ours"),
                "start Docker and run this again",
            )),
        }
    }
    if !fine.is_empty() {
        findings.insert(
            0,
            Finding::ok(
                "ports.published",
                group,
                "Published ports",
                format!("{} free or held by this stack", fine.join(", ")),
            ),
        );
    }
    findings
}

#[cfg(test)]
mod tests;
