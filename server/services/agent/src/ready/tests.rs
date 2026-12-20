use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

#[tokio::test]
async fn a_gateway_that_answers_is_ready() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/health/readiness"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    assert!(LitellmReady::new(&server.uri()).check().await.is_ok());
    assert!(
        LitellmReady::new(&format!("{}/", server.uri()))
            .check()
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_gateway_that_fails_is_not_ready_and_says_how() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let error = LitellmReady::new(&server.uri()).check().await.unwrap_err();
    assert!(error.contains("503"), "{error}");
}

#[tokio::test]
async fn an_unreachable_gateway_is_not_ready() {
    assert_eq!(
        LitellmReady::new("http://127.0.0.1:1")
            .check()
            .await
            .unwrap_err(),
        "not reachable"
    );
    assert_eq!(LitellmReady::new("http://127.0.0.1:1").name(), "litellm");
}
