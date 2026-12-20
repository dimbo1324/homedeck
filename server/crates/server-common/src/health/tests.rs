use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use serde_json::Value;
use tower::ServiceExt;

use super::*;

struct Fake {
    name: &'static str,
    outcome: std::result::Result<(), &'static str>,
}

#[async_trait]
impl ReadinessCheck for Fake {
    fn name(&self) -> &'static str {
        self.name
    }
    async fn check(&self) -> std::result::Result<(), String> {
        self.outcome.map_err(str::to_string)
    }
}

async fn get(router: Router, path: &str) -> (StatusCode, String) {
    let response = router
        .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

#[tokio::test]
async fn liveness_needs_no_dependency() {
    let router = router(vec![Box::new(Fake {
        name: "db",
        outcome: Err("down"),
    })]);
    assert_eq!(
        get(router, "/healthz").await,
        (StatusCode::OK, "ok".to_string())
    );
}

#[tokio::test]
async fn readiness_is_ok_when_every_check_passes() {
    let router = router(vec![
        Box::new(Fake {
            name: "nats",
            outcome: Ok(()),
        }),
        Box::new(Fake {
            name: "postgres",
            outcome: Ok(()),
        }),
    ]);
    let (status, body) = get(router, "/readyz").await;
    assert_eq!(status, StatusCode::OK);
    let json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["ready"], true);
    assert_eq!(json["checks"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn one_failing_check_makes_the_service_not_ready_and_says_which() {
    let router = router(vec![
        Box::new(Fake {
            name: "nats",
            outcome: Ok(()),
        }),
        Box::new(Fake {
            name: "postgres",
            outcome: Err("connection refused"),
        }),
    ]);
    let (status, body) = get(router, "/readyz").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["ready"], false);
    assert_eq!(json["checks"][1]["name"], "postgres");
    assert_eq!(json["checks"][1]["error"], "connection refused");
    assert_eq!(json["checks"][0]["ok"], true);
}

#[tokio::test]
async fn a_service_with_no_checks_is_ready() {
    let (status, _) = get(router(vec![]), "/readyz").await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn serve_stops_when_the_token_is_cancelled() {
    let cancel = CancellationToken::new();
    let task = tokio::spawn(serve(
        "127.0.0.1:0".parse().unwrap(),
        router(vec![]),
        cancel.clone(),
    ));
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    cancel.cancel();
    let outcome = tokio::time::timeout(std::time::Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
    assert!(outcome.is_ok());
}
