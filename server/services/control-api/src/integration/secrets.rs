use std::collections::BTreeMap;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use server_common::SecretString;
use server_common::api::BotTokenReport;
use server_common::config::{SecretsConfig, ServerConfig};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::harness::{Harness, Options};
use crate::secret_watch::{pass, record_bot_token};

const KEY: &str = "invented-litellm-key";

async fn litellm(server: &MockServer, health: Value) {
    server.reset().await;
    Mock::given(method("GET"))
        .and(path("/health"))
        .and(header("authorization", format!("Bearer {KEY}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(health))
        .mount(server)
        .await;
}

fn all_work() -> Value {
    json!({
        "healthy_endpoints": [{ "model": "gemini/flash" }, { "model": "groq/llama" }],
        "unhealthy_endpoints": [],
    })
}

fn refused_gemini() -> Value {
    json!({
        "healthy_endpoints": [{ "model": "groq/llama" }],
        "unhealthy_endpoints": [{ "model": "gemini/flash", "error": "401 invalid key sk-PART-OF-A-KEY" }],
    })
}

async fn harness(server: &MockServer) -> Harness {
    let tomorrow = Timestamp::now()
        .to_zoned(TimeZone::UTC)
        .date()
        .tomorrow()
        .expect("a date");
    let config = ServerConfig {
        secrets: SecretsConfig {
            expires: BTreeMap::from([("mistral_api_key".to_string(), tomorrow.to_string())]),
            ..SecretsConfig::default()
        },
        ..ServerConfig::default()
    };
    Harness::start_with(Options {
        config,
        litellm_url: server.uri(),
        ..Options::default()
    })
    .await
}

fn verdict_of(report: &Value, name: &str) -> String {
    report["secrets"]
        .as_array()
        .expect("secrets")
        .iter()
        .find(|secret| secret["name"] == name)
        .expect("the secret")["verdict"]
        .as_str()
        .expect("a verdict")
        .to_string()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_refused_key_and_a_near_expiry_are_each_told_once_and_a_recovery_too() {
    let server = MockServer::start().await;
    let harness = harness(&server).await;
    let key = SecretString::new(KEY);
    litellm(&server, refused_gemini()).await;
    let report = BotTokenReport {
        verdict: "valid".to_string(),
    };
    record_bot_token(&harness.state, &report)
        .await
        .expect("kept");

    pass(&harness.state, Some(&key)).await.expect("a pass");
    assert_eq!(
        harness.count_events("ALERT", "evt.alert.warning").await,
        0,
        "a key that never worked is not one that stopped working"
    );
    litellm(&server, all_work()).await;
    pass(&harness.state, Some(&key)).await.expect("a pass");
    litellm(&server, refused_gemini()).await;
    pass(&harness.state, Some(&key)).await.expect("a pass");
    pass(&harness.state, Some(&key)).await.expect("a pass");
    assert_eq!(harness.count_events("ALERT", "evt.alert.warning").await, 1);
    assert_eq!(harness.count_events("ALERT", "evt.alert.info").await, 1);
    let warning = harness
        .last_event("ALERT", "evt.alert.warning")
        .await
        .expect("an alert");
    assert_eq!(warning["payload"]["code"], "secret_invalid");
    assert_eq!(warning["payload"]["details"]["subject"], "gemini_api_key");
    assert!(!warning.to_string().contains("PART-OF-A-KEY"));
    let expiring = harness
        .last_event("ALERT", "evt.alert.info")
        .await
        .expect("an alert");
    assert_eq!(expiring["payload"]["code"], "secret_expiring");
    assert_eq!(expiring["payload"]["details"]["subject"], "mistral_api_key");

    let (_, report) = harness.get("/v1/secrets").await;
    assert_eq!(verdict_of(&report, "gemini_api_key"), "rejected");
    assert_eq!(verdict_of(&report, "groq_api_key"), "valid");
    assert_eq!(verdict_of(&report, "bot_token"), "valid");
    assert_eq!(verdict_of(&report, "telegram_session"), "unknown");
    assert!(!report.to_string().contains("PART-OF-A-KEY"));

    litellm(&server, all_work()).await;
    pass(&harness.state, Some(&key)).await.expect("a pass");
    let recovered = harness
        .last_event("ALERT", "evt.alert.info")
        .await
        .expect("an alert");
    assert_eq!(recovered["payload"]["code"], "secret_recovered");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_litellm_that_does_not_answer_neither_alarms_nor_clears_an_alarm() {
    let server = MockServer::start().await;
    let harness = harness(&server).await;
    let key = SecretString::new(KEY);
    litellm(&server, all_work()).await;
    pass(&harness.state, Some(&key)).await.expect("a pass");
    litellm(&server, refused_gemini()).await;
    pass(&harness.state, Some(&key)).await.expect("a pass");
    server.reset().await;
    pass(&harness.state, Some(&key)).await.expect("a pass");
    pass(&harness.state, None).await.expect("a pass");
    let (_, report) = harness.get("/v1/secrets").await;
    assert_eq!(verdict_of(&report, "gemini_api_key"), "rejected");
    assert_eq!(harness.count_events("ALERT", "evt.alert.warning").await, 1);
}
