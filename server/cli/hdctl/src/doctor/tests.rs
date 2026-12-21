use std::path::Path;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::finding::{Finding, Group, Status};
use super::secrets::SECRETS;
use super::{Inputs, collect};
use crate::layout::{Layout, Mode, Vars};

const TOKEN: &str = "test-internal-token-value";
const SECRET_CONTENT: &str = "very-secret-content-of-a-file";

struct Setup {
    root: tempfile::TempDir,
    stack: MockServer,
    docker: MockServer,
}

async fn setup() -> Setup {
    let root = tempfile::tempdir().expect("a directory");
    let deploy = root.path().join("deploy");
    let data = root.path().join("data");
    let secrets = root.path().join("secrets");
    for dir in [&deploy, &data.join("config"), &secrets] {
        std::fs::create_dir_all(dir).expect("a folder");
    }
    std::fs::write(deploy.join("compose.yaml"), "services: {}\n").expect("compose");
    std::fs::write(
        deploy.join(".env"),
        format!(
            "COMPOSE_FILE=compose.yaml\nCOMPOSE_PROFILES=core\nHOMEDECK_DATA={}\nHOMEDECK_SECRETS={}\n",
            data.display(),
            secrets.display()
        ),
    )
    .expect(".env");
    std::fs::write(
        data.join("config").join("server.toml"),
        "[owner]\ntelegram_ids = [1]\n",
    )
    .expect("server.toml");
    for (name, _) in SECRETS {
        std::fs::write(secrets.join(format!("{name}.txt")), SECRET_CONTENT).expect("a secret");
    }

    let stack = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/healthz"))
        .respond_with(ResponseTemplate::new(200).set_body_string("ok"))
        .mount(&stack)
        .await;
    Mock::given(method("GET"))
        .and(path("/readyz"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"ready": true, "checks": []})),
        )
        .mount(&stack)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/status"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&stack)
        .await;

    let docker = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/version"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"Version": "27.0.1", "ApiVersion": "1.46"})),
        )
        .mount(&docker)
        .await;
    Mock::given(method("GET"))
        .and(path("/containers/json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&docker)
        .await;
    Setup {
        root,
        stack,
        docker,
    }
}

fn host_layout(setup: &Setup) -> Layout {
    let mut vars = Vars::new();
    vars.insert(
        "DOCKER_HOST".to_string(),
        setup.docker.uri().replace("http://", "tcp://"),
    );
    Layout::resolve(
        Mode::Host,
        vars,
        Some(&setup.root.path().join("deploy")),
        Path::new("."),
    )
}

fn inputs(url: &str, token: Result<String, String>) -> Inputs<'_> {
    Inputs {
        api_url: url,
        agent_url: url,
        token,
        models: false,
    }
}

fn find<'a>(findings: &'a [Finding], check: &str) -> &'a Finding {
    findings
        .iter()
        .find(|finding| finding.check == check)
        .unwrap_or_else(|| panic!("no finding {check}"))
}

#[tokio::test]
async fn a_healthy_looking_host_gets_a_finding_for_every_group_it_can_see() {
    let setup = setup().await;
    let layout = host_layout(&setup);
    let url = setup.stack.uri();
    let findings = collect(&layout, inputs(&url, Ok(TOKEN.to_string()))).await;

    assert_eq!(find(&findings, "docker.answers").status, Status::Ok);
    assert_eq!(find(&findings, "setup.server_toml").status, Status::Ok);
    assert_eq!(find(&findings, "secrets.clean").status, Status::Ok);
    assert_eq!(find(&findings, "access.token").status, Status::Ok);
    assert_eq!(find(&findings, "services.ready").status, Status::Ok);
    assert_eq!(
        find(&findings, "docker.container").status,
        Status::Problem,
        "the mock Docker lists no container of the stack"
    );
    assert_eq!(
        find(&findings, "model_calls.asked").status,
        Status::NotChecked
    );
    for group in [
        Group::Docker,
        Group::Setup,
        Group::Secrets,
        Group::Access,
        Group::Services,
        Group::ModelCalls,
        Group::Clock,
    ] {
        assert!(
            findings.iter().any(|finding| finding.group == group),
            "{group:?}"
        );
    }
}

#[tokio::test]
async fn the_findings_come_out_in_the_order_of_their_groups() {
    let setup = setup().await;
    let layout = host_layout(&setup);
    let url = setup.stack.uri();
    let findings = collect(&layout, inputs(&url, Ok(TOKEN.to_string()))).await;
    let groups: Vec<Group> = findings.iter().map(|finding| finding.group).collect();
    let mut ordered = groups.clone();
    ordered.sort();
    assert_eq!(groups, ordered);
}

#[tokio::test]
async fn a_missing_token_is_one_finding_among_the_others_not_a_crash() {
    let setup = setup().await;
    let layout = host_layout(&setup);
    let url = setup.stack.uri();
    let findings = collect(
        &layout,
        inputs(&url, Err("no token: pass --token-file".to_string())),
    )
    .await;
    let access = find(&findings, "access.token");
    assert_eq!(access.status, Status::Problem);
    assert!(access.fix.is_some());
    assert_eq!(find(&findings, "docker.answers").status, Status::Ok);
}

#[tokio::test]
async fn nothing_a_secret_file_holds_reaches_a_finding() {
    let setup = setup().await;
    let layout = host_layout(&setup);
    let url = setup.stack.uri();
    let findings = collect(&layout, inputs(&url, Ok(TOKEN.to_string()))).await;
    let printed = format!("{findings:?}");
    assert!(!printed.contains(SECRET_CONTENT));
    assert!(!printed.contains(TOKEN));
}

#[tokio::test]
async fn without_a_docker_the_report_still_comes_and_says_so() {
    let setup = setup().await;
    let mut layout = host_layout(&setup);
    layout
        .vars
        .insert("DOCKER_HOST".to_string(), "tcp://127.0.0.1:1".to_string());
    let url = setup.stack.uri();
    let findings = collect(&layout, inputs(&url, Ok(TOKEN.to_string()))).await;
    assert_eq!(find(&findings, "docker.answers").status, Status::Problem);
    assert_eq!(find(&findings, "services.ready").status, Status::Ok);
}

#[tokio::test]
async fn a_container_reports_what_it_cannot_see_as_not_checked() {
    let setup = setup().await;
    let mut vars = Vars::new();
    vars.insert("HOMEDECK_SERVICE".to_string(), "control-api".to_string());
    vars.insert("COMPOSE_PROFILES".to_string(), "core".to_string());
    vars.insert(
        "DOCKER_PROXY_URL".to_string(),
        "http://127.0.0.1:1".to_string(),
    );
    let layout = Layout::resolve(Mode::Container, vars, None, Path::new("."));
    let url = setup.stack.uri();
    let findings = collect(&layout, inputs(&url, Ok(TOKEN.to_string()))).await;
    assert_eq!(find(&findings, "docker.answers").status, Status::NotChecked);
    assert_eq!(
        find(&findings, "ports.published").status,
        Status::NotChecked
    );
    assert_eq!(find(&findings, "setup.env").status, Status::NotChecked);
    assert_eq!(find(&findings, "clock.skew").status, Status::NotChecked);
}
