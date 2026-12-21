use pretty_assertions::assert_eq;
use serde_json::json;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{AccessFact, classify, gather, judge};
use crate::doctor::finding::Status;
use crate::error::CliError;

#[test]
fn errors_become_the_fact_that_names_what_to_fix() {
    assert_eq!(classify(Ok(())), AccessFact::Accepted);
    assert_eq!(
        classify(Err(CliError::Unauthorized("no".to_string()))),
        AccessFact::Rejected
    );
    assert_eq!(
        classify(Err(CliError::Transport {
            target: "the control API".to_string(),
            reason: "the connection was refused or failed".to_string()
        })),
        AccessFact::Unreachable("the connection was refused or failed".to_string())
    );
    assert_eq!(
        classify(Err(CliError::Api {
            code: "internal".to_string(),
            message: "boom".to_string()
        })),
        AccessFact::Failed("internal".to_string())
    );
}

#[test]
fn only_an_accepted_token_is_fine_and_every_other_state_has_a_fix() {
    for (fact, status) in [
        (AccessFact::Accepted, Status::Ok),
        (AccessFact::Rejected, Status::Problem),
        (AccessFact::NoToken("none".to_string()), Status::Problem),
        (AccessFact::Unreachable("x".to_string()), Status::Problem),
        (AccessFact::Failed("x".to_string()), Status::Problem),
    ] {
        let findings = judge(&fact);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].status, status, "{fact:?}");
        assert_eq!(findings[0].fix.is_some(), status == Status::Problem);
    }
}

#[tokio::test]
async fn a_missing_token_is_a_finding_and_sends_nothing() {
    let server = MockServer::start().await;
    let fact = gather(&server.uri(), &server.uri(), Err("no token".to_string())).await;
    assert_eq!(fact, AccessFact::NoToken("no token".to_string()));
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .is_empty()
    );
}

#[tokio::test]
async fn the_token_is_sent_as_a_bearer_and_a_200_accepts_it() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/status"))
        .and(header("authorization", "Bearer the-token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&server)
        .await;
    let fact = gather(&server.uri(), &server.uri(), Ok("the-token".to_string())).await;
    assert_eq!(fact, AccessFact::Accepted);
}

#[tokio::test]
async fn a_401_is_a_rejected_token_and_never_echoes_it() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/status"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({
            "code": "unauthorized", "message": "bad token"
        })))
        .mount(&server)
        .await;
    let fact = gather(&server.uri(), &server.uri(), Ok("the-token".to_string())).await;
    assert_eq!(fact, AccessFact::Rejected);
    let text = format!("{:?}", judge(&fact));
    assert!(!text.contains("the-token"));
}

#[tokio::test]
async fn a_closed_port_is_unreachable() {
    let fact = gather(
        "http://127.0.0.1:1",
        "http://127.0.0.1:1",
        Ok("t".to_string()),
    )
    .await;
    assert!(matches!(fact, AccessFact::Unreachable(_)), "{fact:?}");
}
