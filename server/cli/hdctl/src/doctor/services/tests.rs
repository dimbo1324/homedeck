use pretty_assertions::assert_eq;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{
    Dependency, Probe, ServiceProbe, ServicesFacts, gather, judge, parse_dependencies, plan,
};
use crate::doctor::finding::Status;
use crate::doctor::stack::{SERVICES, ServiceSpec, expected, parse_profiles};
use crate::layout::{Layout, Mode, Vars};

fn specs(profiles: &str) -> Vec<&'static ServiceSpec> {
    expected(&parse_profiles(profiles))
}

fn layout(mode: Mode) -> Layout {
    Layout::resolve(mode, Vars::new(), None, std::path::Path::new("."))
}

fn answered(service: &'static str, health: u16, ready: Option<u16>) -> ServiceProbe {
    ServiceProbe {
        service,
        probe: Probe::Answered {
            health,
            ready,
            dependencies: Vec::new(),
        },
    }
}

fn dependency(name: &str, ok: bool, error: Option<&str>) -> Dependency {
    Dependency {
        name: name.to_string(),
        ok,
        error: error.map(str::to_string),
    }
}

fn known(probes: Vec<ServiceProbe>) -> ServicesFacts {
    ServicesFacts::Known {
        probes,
        unreachable_from_here: Vec::new(),
    }
}

#[test]
fn inside_the_stack_every_service_on_the_core_network_is_asked_by_name() {
    let plan = plan(
        Mode::Container,
        &specs("core,ai,media"),
        "http://localhost:8080",
        "http://localhost:8090",
    );
    let bases: Vec<(&str, &str)> = plan
        .targets
        .iter()
        .map(|target| (target.service, target.base.as_str()))
        .collect();
    assert!(bases.contains(&("control-api", "http://control-api:8080")));
    assert!(bases.contains(&("litellm", "http://litellm:4000")));
    assert!(bases.contains(&("agent", "http://agent:8080")));
    assert_eq!(plan.unreachable_from_here, ["linker"]);
    assert!(
        !plan.targets.iter().any(|target| target.service == "nats"),
        "a service without an HTTP port is left to Docker's own health check"
    );
}

#[test]
fn from_the_host_only_the_two_published_services_are_asked() {
    let plan = plan(
        Mode::Host,
        &specs("core,ai"),
        "http://127.0.0.1:8080/",
        "http://127.0.0.1:8090",
    );
    let bases: Vec<(&str, &str)> = plan
        .targets
        .iter()
        .map(|target| (target.service, target.base.as_str()))
        .collect();
    assert_eq!(
        bases,
        [
            ("control-api", "http://127.0.0.1:8080"),
            ("agent", "http://127.0.0.1:8090")
        ]
    );
    assert_eq!(
        plan.unreachable_from_here,
        [
            "collector",
            "indexer",
            "bot",
            "litellm",
            "enricher",
            "analytics"
        ]
    );
}

#[test]
fn every_web_service_of_the_table_lands_in_a_target_or_in_the_unreachable_list() {
    let all: Vec<&ServiceSpec> = SERVICES.iter().collect();
    for mode in [Mode::Host, Mode::Container] {
        let plan = plan(mode, &all, "http://a:1", "http://b:2");
        let web = SERVICES
            .iter()
            .filter(|spec| spec.http_port.is_some())
            .count();
        assert_eq!(
            plan.targets.len() + plan.unreachable_from_here.len(),
            web,
            "{mode:?}"
        );
    }
}

#[test]
fn a_readiness_body_names_its_dependencies_and_anything_else_names_none() {
    let body = json!({
        "ready": false,
        "checks": [
            {"name": "postgres", "ok": true, "error": null},
            {"name": "nats", "ok": false, "error": "Disconnected"}
        ]
    });
    assert_eq!(
        parse_dependencies(body.to_string().as_bytes()),
        [
            dependency("postgres", true, None),
            dependency("nats", false, Some("Disconnected"))
        ]
    );
    assert!(parse_dependencies(b"not json").is_empty());
    assert!(parse_dependencies(br#"{"status":"healthy","db":"connected"}"#).is_empty());
}

#[test]
fn services_that_are_alive_and_ready_make_one_ok_line() {
    let findings = judge(&known(vec![
        answered("agent", 200, Some(200)),
        answered("control-api", 200, Some(200)),
    ]));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].status, Status::Ok);
    assert!(findings[0].detail.contains("agent, control-api"));
}

#[test]
fn a_service_that_does_not_answer_is_a_problem_with_where_to_look() {
    let findings = judge(&known(vec![ServiceProbe {
        service: "indexer",
        probe: Probe::Unreachable("the connection was refused or failed".to_string()),
    }]));
    assert_eq!(findings[0].status, Status::Problem);
    assert!(findings[0].title.contains("indexer"));
    let fix = findings[0].fix.as_deref().expect("a fix");
    assert!(fix.contains("docker compose ps indexer"));
    assert!(fix.contains("docker compose logs --tail 50 indexer"));
}

#[test]
fn a_failing_dependency_is_named_and_leads_the_fix() {
    let findings = judge(&known(vec![ServiceProbe {
        service: "indexer",
        probe: Probe::Answered {
            health: 200,
            ready: Some(503),
            dependencies: vec![
                dependency("postgres", true, None),
                dependency("nats", false, Some("Disconnected")),
            ],
        },
    }]));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].status, Status::Problem);
    assert!(findings[0].detail.contains("nats (Disconnected)"));
    assert!(!findings[0].detail.contains("postgres"));
    assert!(
        findings[0]
            .fix
            .as_deref()
            .expect("a fix")
            .contains("docker compose ps nats")
    );
}

#[test]
fn a_not_ready_service_without_a_named_dependency_is_still_a_problem() {
    let findings = judge(&known(vec![answered("litellm", 200, Some(503))]));
    assert_eq!(findings[0].status, Status::Problem);
    assert!(findings[0].detail.contains("HTTP 503"));
}

#[test]
fn a_failing_healthz_is_a_problem_and_a_silent_readyz_a_warning() {
    let findings = judge(&known(vec![
        answered("bot", 500, Some(200)),
        answered("vision", 200, None),
    ]));
    assert_eq!(findings[0].status, Status::Problem);
    assert!(findings[0].detail.contains("/healthz answers HTTP 500"));
    assert_eq!(findings[1].status, Status::Warning);
}

#[test]
fn what_cannot_be_asked_from_here_is_not_checked_never_fine() {
    let findings = judge(&ServicesFacts::Known {
        probes: vec![answered("control-api", 200, Some(200))],
        unreachable_from_here: vec!["indexer", "bot"],
    });
    let last = findings.last().expect("a finding");
    assert_eq!(last.status, Status::NotChecked);
    assert!(last.detail.contains("indexer, bot"));
    assert!(last.detail.contains("hdctl doctor"));
    let unknown = judge(&ServicesFacts::NotChecked("no profiles".to_string()));
    assert_eq!(unknown[0].status, Status::NotChecked);
}

#[test]
fn every_problem_and_warning_has_a_fix() {
    let findings = judge(&known(vec![
        answered("a", 500, None),
        answered("b", 200, None),
        answered("c", 200, Some(503)),
        ServiceProbe {
            service: "d",
            probe: Probe::Unreachable("x".to_string()),
        },
    ]));
    for finding in findings {
        if matches!(finding.status, Status::Problem | Status::Warning) {
            assert!(finding.fix.is_some(), "{finding:?}");
        }
    }
}

#[tokio::test]
async fn the_probe_reads_both_routes_and_the_failing_dependency_of_a_live_server() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/healthz"))
        .respond_with(ResponseTemplate::new(200).set_body_string("ok"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/readyz"))
        .respond_with(ResponseTemplate::new(503).set_body_json(json!({
            "ready": false,
            "checks": [{"name": "postgres", "ok": false, "error": "timeout"}]
        })))
        .mount(&server)
        .await;
    let all = specs("core");
    let only_api: Vec<&ServiceSpec> = all
        .into_iter()
        .filter(|spec| spec.name == "control-api")
        .collect();
    let facts = gather(
        &layout(Mode::Host),
        Some(&only_api),
        &server.uri(),
        &server.uri(),
    )
    .await;
    let ServicesFacts::Known { probes, .. } = &facts else {
        panic!("expected known facts, got {facts:?}");
    };
    assert_eq!(
        probes[0].probe,
        Probe::Answered {
            health: 200,
            ready: Some(503),
            dependencies: vec![dependency("postgres", false, Some("timeout"))],
        }
    );
    assert!(judge(&facts)[0].detail.contains("postgres (timeout)"));
}

#[tokio::test]
async fn a_refused_connection_is_unreachable_not_a_crash() {
    let all = specs("core");
    let only_api: Vec<&ServiceSpec> = all
        .into_iter()
        .filter(|spec| spec.name == "control-api")
        .collect();
    let facts = gather(
        &layout(Mode::Host),
        Some(&only_api),
        "http://127.0.0.1:1",
        "http://127.0.0.1:1",
    )
    .await;
    let ServicesFacts::Known { probes, .. } = &facts else {
        panic!("expected known facts, got {facts:?}");
    };
    assert!(matches!(probes[0].probe, Probe::Unreachable(_)));
}

#[tokio::test]
async fn without_known_profiles_nothing_is_probed() {
    let facts = gather(&layout(Mode::Host), None, "http://a:1", "http://b:2").await;
    assert!(matches!(facts, ServicesFacts::NotChecked(_)));
}
