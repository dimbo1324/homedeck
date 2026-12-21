use pretty_assertions::assert_eq;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{Container, DockerFacts, DockerUp, Health, containers_from_json, gather, judge};
use crate::doctor::docker_api::Endpoint;
use crate::doctor::finding::Status;
use crate::doctor::stack::{SERVICES, ServiceSpec};

fn container(service: &str, state: &str, health: Health) -> Container {
    Container {
        service: service.to_string(),
        state: state.to_string(),
        health,
        published: Vec::new(),
    }
}

fn up(containers: Vec<Container>) -> DockerFacts {
    DockerFacts::Up(DockerUp {
        version: "27.3.1".to_string(),
        api_version: "1.47".to_string(),
        containers: Ok(containers),
    })
}

fn specs(names: &[&str]) -> Vec<&'static ServiceSpec> {
    names
        .iter()
        .map(|name| {
            SERVICES
                .iter()
                .find(|spec| spec.name == *name)
                .expect("a service")
        })
        .collect()
}

fn statuses(facts: &DockerFacts, expected: Option<&[&ServiceSpec]>) -> Vec<(String, Status)> {
    judge(facts, expected)
        .into_iter()
        .map(|finding| (finding.title, finding.status))
        .collect()
}

#[test]
fn containers_are_read_from_the_engines_list_and_only_of_this_project() {
    let list = json!([
        { "Labels": { "com.docker.compose.project": "homedeck-server", "com.docker.compose.service": "agent" },
          "State": "running", "Status": "Up 3 minutes (healthy)",
          "Ports": [{ "IP": "127.0.0.1", "PrivatePort": 8080, "PublicPort": 8090, "Type": "tcp" }, { "PrivatePort": 9 }] },
        { "Labels": { "com.docker.compose.project": "homedeck-server", "com.docker.compose.service": "bot" },
          "State": "restarting", "Status": "Restarting (1) 5 seconds ago" },
        { "Labels": { "com.docker.compose.project": "other", "com.docker.compose.service": "agent" },
          "State": "running", "Status": "Up" },
        { "Labels": {}, "State": "running", "Status": "Up" },
        { "Names": ["/x"] }
    ]);
    let found = containers_from_json(&list, "homedeck-server");
    assert_eq!(
        found,
        vec![
            Container {
                service: "agent".to_string(),
                state: "running".to_string(),
                health: Health::Healthy,
                published: vec![8090],
            },
            container("bot", "restarting", Health::NoCheck),
        ]
    );
    assert!(containers_from_json(&json!({}), "homedeck-server").is_empty());
}

#[test]
fn health_is_read_from_the_status_text() {
    let statuses = [
        ("Up 2 hours (unhealthy)", Health::Unhealthy),
        ("Up 2 hours (healthy)", Health::Healthy),
        ("Up 5 seconds (health: starting)", Health::Starting),
        ("Up 2 hours", Health::NoCheck),
    ];
    for (status, expected) in statuses {
        let list = json!([{
            "Labels": { "com.docker.compose.project": "p", "com.docker.compose.service": "s" },
            "State": "running", "Status": status
        }]);
        assert_eq!(
            containers_from_json(&list, "p")[0].health,
            expected,
            "{status}"
        );
    }
}

#[test]
fn a_healthy_stack_is_one_ok_line() {
    let facts = up(vec![
        container("nats", "running", Health::Healthy),
        container("postgres", "running", Health::Healthy),
        container("valkey", "running", Health::NoCheck),
    ]);
    let expected = specs(&["nats", "postgres", "valkey"]);
    let found = judge(&facts, Some(&expected[..]));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].title, "Docker answers");
    assert_eq!(found[0].detail, "version 27.3.1, API 1.47");
    assert_eq!(found[1].title, "Containers");
    assert_eq!(found[1].detail, "3 of 3 running and not unhealthy");
    assert!(found.iter().all(|finding| finding.status == Status::Ok));
}

#[test]
fn a_missing_stopped_unhealthy_or_starting_container_is_named_with_a_fix() {
    let facts = up(vec![
        container("nats", "exited", Health::NoCheck),
        container("postgres", "running", Health::Unhealthy),
        container("valkey", "running", Health::Starting),
        container("indexer", "running", Health::Healthy),
    ]);
    let expected = specs(&["nats", "postgres", "valkey", "indexer", "bot"]);
    let found = judge(&facts, Some(&expected[..]));
    let by_title = |title: &str| {
        found
            .iter()
            .find(|finding| finding.title == title)
            .unwrap_or_else(|| panic!("{title} in {found:?}"))
    };
    assert_eq!(by_title("Container nats").detail, "is exited");
    assert_eq!(by_title("Container nats").status, Status::Problem);
    assert_eq!(by_title("Container postgres").detail, "is unhealthy");
    assert!(
        by_title("Container postgres")
            .fix
            .as_deref()
            .expect("a fix")
            .contains("docker compose logs --tail 50 postgres")
    );
    assert_eq!(by_title("Container valkey").status, Status::Warning);
    assert_eq!(by_title("Container bot").detail, "does not exist");
    assert!(
        by_title("Container bot")
            .fix
            .as_deref()
            .expect("a fix")
            .contains("docker compose up -d bot")
    );
    assert_eq!(
        by_title("Containers").detail,
        "1 of 5 running and not unhealthy"
    );
}

#[test]
fn without_known_profiles_only_the_containers_that_exist_are_judged() {
    let facts = up(vec![
        container("nats", "running", Health::Healthy),
        container("bot", "dead", Health::NoCheck),
    ]);
    let seen = statuses(&facts, None);
    assert!(seen.contains(&("Container bot".to_string(), Status::Problem)));
    assert!(!seen.iter().any(|(title, _)| title == "Container postgres"));
}

#[test]
fn an_empty_stack_is_a_problem_not_an_ok() {
    let found = judge(&up(Vec::new()), None);
    assert_eq!(found[1].status, Status::Problem);
    assert!(
        found[1]
            .fix
            .as_deref()
            .expect("a fix")
            .contains("docker compose up -d --build")
    );
}

#[test]
fn docker_down_is_a_problem_and_no_endpoint_is_not_checked() {
    let down = judge(&DockerFacts::Down("cannot open the pipe".to_string()), None);
    assert_eq!(down.len(), 1);
    assert_eq!(down[0].status, Status::Problem);
    assert_eq!(down[0].detail, "cannot open the pipe");
    let skipped = judge(
        &DockerFacts::NotChecked("the proxy is off".to_string()),
        None,
    );
    assert_eq!(skipped[0].status, Status::NotChecked);
    assert_eq!(skipped[0].detail, "the proxy is off");
}

#[test]
fn a_refused_container_list_is_not_checked_and_not_a_false_ok() {
    let facts = DockerFacts::Up(DockerUp {
        version: "27".to_string(),
        api_version: "1.47".to_string(),
        containers: Err("Docker answered HTTP 403".to_string()),
    });
    let found = judge(&facts, None);
    assert_eq!(found[0].status, Status::Ok);
    assert_eq!(found[1].status, Status::NotChecked);
    assert!(found[1].detail.contains("403"));
    assert!(facts.containers().is_none());
}

#[tokio::test]
async fn the_facts_are_gathered_from_an_engine() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "Version": "27.3.1", "ApiVersion": "1.47" })),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/containers/json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
            "Labels": { "com.docker.compose.project": "homedeck-server", "com.docker.compose.service": "nats" },
            "State": "running", "Status": "Up 1 minute (healthy)"
        }])))
        .mount(&server)
        .await;
    let endpoint = Endpoint::Http(server.uri());
    let facts = gather(Some(&endpoint), "homedeck-server", "unused").await;
    let DockerFacts::Up(up) = &facts else {
        panic!("{facts:?}");
    };
    assert_eq!(up.version, "27.3.1");
    assert_eq!(up.api_version, "1.47");
    assert_eq!(facts.containers().expect("containers").len(), 1);
}

#[tokio::test]
async fn no_endpoint_and_a_dead_endpoint_are_told_apart() {
    assert_eq!(
        gather(None, "p", "the ops profile is off").await,
        DockerFacts::NotChecked("the ops profile is off".to_string())
    );
    let dead = Endpoint::Http("http://127.0.0.1:1".to_string());
    assert!(matches!(
        gather(Some(&dead), "p", "x").await,
        DockerFacts::Down(_)
    ));
}

#[test]
fn a_silent_proxy_seen_from_a_container_is_a_gap_not_a_stopped_docker() {
    let softened = super::seen_from_container(DockerFacts::Down("no route".to_string()));
    let DockerFacts::NotChecked(reason) = &softened else {
        panic!("expected not checked, got {softened:?}");
    };
    assert!(reason.contains("ops profile"));
    assert_eq!(judge(&softened, None)[0].status, Status::NotChecked);
    let up = DockerFacts::NotChecked("x".to_string());
    assert_eq!(super::seen_from_container(up.clone()), up);
}
