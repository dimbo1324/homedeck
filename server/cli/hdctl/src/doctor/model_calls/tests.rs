use pretty_assertions::assert_eq;
use serde_json::json;
use wiremock::matchers::{body_partial_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{AliasResult, CallOutcome, ModelCallFacts, aliases, explain, gather, judge};
use crate::doctor::finding::Status;
use crate::layout::{Layout, Mode, Vars};
use server_common::privacy::ModelAlias;

const KEY: &str = "sk-test-key-do-not-print";
const REPLY: &str = "a-reply-body-that-must-not-be-printed";

fn host_layout(
    secrets: &std::path::Path,
    url: Option<&str>,
    profiles: &str,
    local: &str,
) -> Layout {
    let mut vars = Vars::new();
    vars.insert(
        "HOMEDECK_SECRETS".to_string(),
        secrets.display().to_string(),
    );
    vars.insert("COMPOSE_PROFILES".to_string(), profiles.to_string());
    vars.insert("HOMEDECK_LOCAL_MODEL".to_string(), local.to_string());
    if let Some(url) = url {
        vars.insert("LITELLM_URL".to_string(), url.to_string());
    }
    Layout::resolve(Mode::Host, vars, None, std::path::Path::new("."))
}

fn secrets_with_key() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::write(dir.path().join("litellm_key.txt"), format!("{KEY}\n")).expect("a key file");
    dir
}

fn completion() -> serde_json::Value {
    json!({
        "model": "gemini-2.5-flash",
        "choices": [{"message": {"role": "assistant", "content": REPLY}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 9, "completion_tokens": 1}
    })
}

#[test]
fn the_cloud_aliases_are_always_tried_and_the_local_ones_only_where_a_local_model_runs() {
    assert_eq!(aliases(false), [ModelAlias::Smart, ModelAlias::Small]);
    assert_eq!(
        aliases(true),
        [
            ModelAlias::Smart,
            ModelAlias::Small,
            ModelAlias::SmartLocal,
            ModelAlias::LocalSmall
        ]
    );
}

#[test]
fn without_the_flag_nothing_is_called_and_it_is_said() {
    let findings = judge(&ModelCallFacts::NotAsked);
    assert_eq!(findings[0].status, Status::NotChecked);
    assert!(findings[0].detail.contains("--models"));
}

#[test]
fn each_failure_is_explained_with_a_fix_and_never_with_the_gateway_text() {
    for (error, expected) in [
        (
            "model gateway: LiteLLM answered 401 Unauthorized for alias smart",
            "refused its own key",
        ),
        (
            "model gateway: LiteLLM answered 429 Too Many Requests for alias smart",
            "over its limit",
        ),
        (
            "model gateway: LiteLLM answered 404 Not Found for alias small",
            "does not know this alias",
        ),
        (
            "model gateway: LiteLLM answered 502 Bad Gateway for alias smart",
            "every provider behind it failed",
        ),
        ("model gateway: LiteLLM is not reachable", "not reachable"),
        (
            "model gateway: LiteLLM did not answer in time",
            "no answer in time",
        ),
        ("model gateway: unreadable answer: eof", "the call failed"),
    ] {
        let (what, fix) = explain(error);
        assert!(what.contains(expected), "{error}: {what}");
        assert!(!fix.is_empty());
    }
}

#[test]
fn a_failed_alias_is_a_problem_an_answered_one_is_fine_and_an_unserved_one_is_not_checked() {
    let findings = judge(&ModelCallFacts::Called(vec![
        AliasResult {
            alias: "smart",
            outcome: CallOutcome::Answered {
                model: "gemini-2.5-flash".to_string(),
                elapsed_ms: 812,
            },
        },
        AliasResult {
            alias: "small",
            outcome: CallOutcome::Failed(
                "model gateway: LiteLLM answered 429 Too Many Requests for alias small".to_string(),
            ),
        },
        AliasResult {
            alias: "smart-local",
            outcome: CallOutcome::NotServed("no local model".to_string()),
        },
    ]));
    let statuses: Vec<Status> = findings.iter().map(|finding| finding.status).collect();
    assert_eq!(statuses, [Status::Ok, Status::Problem, Status::NotChecked]);
    assert!(findings[0].detail.contains("812 ms"));
    assert!(findings[1].fix.is_some());
}

#[tokio::test]
async fn one_call_per_cloud_alias_carries_the_key_and_a_fixed_question() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", format!("Bearer {KEY}").as_str()))
        .and(body_partial_json(json!({"max_tokens": 8})))
        .respond_with(ResponseTemplate::new(200).set_body_json(completion()))
        .expect(2)
        .mount(&server)
        .await;
    let secrets = secrets_with_key();
    let layout = host_layout(secrets.path(), Some(&server.uri()), "core,ai", "off");
    let facts = gather(&layout, true).await;
    let ModelCallFacts::Called(results) = &facts else {
        panic!("expected calls, got {facts:?}");
    };
    let names: Vec<&str> = results.iter().map(|result| result.alias).collect();
    assert_eq!(names, ["smart", "small"]);
    assert!(
        results
            .iter()
            .all(|result| matches!(result.outcome, CallOutcome::Answered { .. }))
    );
    let printed = format!("{facts:?}{:?}", judge(&facts));
    assert!(!printed.contains(KEY), "the key must never be printed");
    assert!(!printed.contains(REPLY), "the reply must never be printed");
}

#[tokio::test]
async fn a_refused_key_is_reported_per_alias_without_the_body() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(401).set_body_string(REPLY))
        .mount(&server)
        .await;
    let secrets = secrets_with_key();
    let layout = host_layout(secrets.path(), Some(&server.uri()), "ai", "off");
    let facts = gather(&layout, true).await;
    let findings = judge(&facts);
    assert_eq!(findings.len(), 2);
    assert!(
        findings
            .iter()
            .all(|finding| finding.status == Status::Problem)
    );
    let printed = format!("{findings:?}");
    assert!(!printed.contains(REPLY));
    assert!(!printed.contains(KEY));
}

#[tokio::test]
async fn nothing_is_called_unless_asked_or_possible() {
    let server = MockServer::start().await;
    let secrets = secrets_with_key();
    let url = server.uri();
    assert_eq!(
        gather(
            &host_layout(secrets.path(), Some(&url), "core,ai", "off"),
            false
        )
        .await,
        ModelCallFacts::NotAsked
    );
    for (layout, why) in [
        (
            host_layout(secrets.path(), Some(&url), "core", "off"),
            "ai profile",
        ),
        (
            host_layout(secrets.path(), None, "core,ai", "off"),
            "publishes no port",
        ),
        (
            host_layout(
                tempfile::tempdir().expect("a directory").path(),
                Some(&url),
                "ai",
                "off",
            ),
            "litellm_key",
        ),
    ] {
        let facts = gather(&layout, true).await;
        let ModelCallFacts::NotChecked(reason) = facts else {
            panic!("expected not checked for {why}, got {facts:?}");
        };
        assert!(reason.contains(why), "{reason}");
    }
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .is_empty()
    );
}

#[tokio::test]
async fn a_machine_with_a_local_model_is_asked_about_four_aliases() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(completion()))
        .mount(&server)
        .await;
    let secrets = secrets_with_key();
    let layout = host_layout(secrets.path(), Some(&server.uri()), "ai,local-llm", "on");
    let ModelCallFacts::Called(results) = gather(&layout, true).await else {
        panic!("expected calls");
    };
    let names: Vec<&str> = results.iter().map(|result| result.alias).collect();
    assert_eq!(names, ["smart", "small", "smart-local", "local-small"]);
}
