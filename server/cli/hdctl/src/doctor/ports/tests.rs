use std::collections::BTreeSet;

use pretty_assertions::assert_eq;

use super::{Listener, PortFacts, gather, judge};
use crate::doctor::docker::DockerFacts;
use crate::doctor::finding::Status;
use crate::doctor::stack::{SERVICES, expected};
use crate::layout::{Layout, Mode, Vars};

fn listener(port: u16, process: Option<&str>) -> Listener {
    Listener {
        port,
        process: process.map(str::to_string),
    }
}

fn known(listeners: Vec<Listener>, ours: Option<&[u16]>) -> PortFacts {
    PortFacts::Known {
        listeners,
        ours: ours.map(|ports| ports.iter().copied().collect::<BTreeSet<u16>>()),
        expected: vec![(8080, "control-api"), (8090, "agent")],
    }
}

#[test]
fn free_ports_and_ports_held_by_our_containers_are_one_ok_line() {
    let found = judge(&known(
        vec![listener(8080, Some("com.docker.backend.exe"))],
        Some(&[8080]),
    ));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].status, Status::Ok);
    assert_eq!(found[0].detail, "8080, 8090 free or held by this stack");
}

#[test]
fn a_port_held_by_something_else_names_the_program_and_the_fix() {
    let found = judge(&known(
        vec![
            listener(8080, Some("node.exe")),
            listener(8080, Some("node.exe")),
        ],
        Some(&[]),
    ));
    assert_eq!(found[0].status, Status::Ok, "8090 is free");
    assert_eq!(found[1].status, Status::Problem);
    assert_eq!(found[1].title, "Port 8080 (control-api)");
    assert_eq!(found[1].detail, "is held by node.exe, not by this stack");
    assert!(
        found[1]
            .fix
            .as_deref()
            .expect("a fix")
            .contains("another port in compose.yaml")
    );
}

#[test]
fn a_holder_without_a_name_is_another_program() {
    let found = judge(&known(vec![listener(8090, None)], Some(&[])));
    assert_eq!(
        found[1].detail,
        "is held by another program, not by this stack"
    );
}

#[test]
fn when_docker_is_silent_a_held_port_is_a_warning_not_a_verdict() {
    let found = judge(&known(vec![listener(8080, Some("x"))], None));
    assert_eq!(found[1].status, Status::Warning);
    assert!(found[1].detail.contains("did not say"));
}

#[test]
fn not_checked_carries_its_reason() {
    let found = judge(&PortFacts::NotChecked("in a container".to_string()));
    assert_eq!(found[0].status, Status::NotChecked);
    assert_eq!(found[0].detail, "in a container");
}

fn container_layout() -> Layout {
    Layout {
        mode: Mode::Container,
        deploy_dir: None,
        dotenv: None,
        vars: Vars::new(),
        data_dir: None,
        secrets_dir: None,
        paths: None,
    }
}

#[tokio::test]
async fn a_container_does_not_pretend_to_see_the_hosts_sockets() {
    let specs = expected(&["core".to_string()]);
    let facts = gather(
        &container_layout(),
        &specs,
        &DockerFacts::NotChecked("x".to_string()),
    )
    .await;
    assert!(matches!(facts, PortFacts::NotChecked(_)));
}

#[tokio::test]
async fn on_the_host_the_expected_ports_are_those_the_profiles_publish() {
    let specs = expected(&["core".to_string(), "ai".to_string(), "ops".to_string()]);
    let mut layout = container_layout();
    layout.mode = Mode::Host;
    let facts = gather(&layout, &specs, &DockerFacts::NotChecked("x".to_string())).await;
    match facts {
        PortFacts::Known { expected, ours, .. } => {
            assert_eq!(
                expected,
                [
                    (8080, "control-api"),
                    (8090, "agent"),
                    (3001, "uptime-kuma"),
                    (8888, "dozzle")
                ]
            );
            assert_eq!(ours, None);
        }
        PortFacts::NotChecked(reason) => assert!(reason.contains("sockets"), "{reason}"),
    }
    assert!(SERVICES.iter().any(|spec| spec.published == Some(8080)));
}
