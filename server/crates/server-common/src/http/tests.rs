use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use serde_json::Value;
use tower::ServiceExt;
use tracing_subscriber::layer::SubscriberExt;

use crate::logging::{JsonLayer, Sink, trace_id};

#[derive(Default)]
struct Buffer(Mutex<Vec<u8>>);

impl Sink for Buffer {
    fn line(&self, line: &[u8]) {
        self.0.lock().unwrap().extend_from_slice(line);
    }
}

fn app() -> Router {
    Router::new()
        .route("/v1/chats/{reference}", get(|| async { "found" }))
        .route("/boom", get(|| async { StatusCode::INTERNAL_SERVER_ERROR }))
        .route("/healthz", get(|| async { "ok" }))
        .layer(axum::middleware::from_fn(super::log_requests))
}

async fn call(uri: &str, trace: Option<&str>) -> (StatusCode, Option<String>, Vec<Value>) {
    let buffer = Arc::new(Buffer::default());
    let layer = JsonLayer::new("api", buffer.clone(), Arc::new(AtomicBool::new(false)));
    let subscriber = tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new("info"))
        .with(layer);
    let _guard = tracing::subscriber::set_default(subscriber);
    let mut request = Request::get(uri);
    if let Some(trace) = trace {
        request = request.header(trace_id::HTTP_HEADER, trace);
    }
    let response = app()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let echoed = response
        .headers()
        .get(trace_id::HTTP_HEADER)
        .map(|value| value.to_str().unwrap().to_string());
    let bytes = buffer.0.lock().unwrap().clone();
    let lines = String::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (response.status(), echoed, lines)
}

#[tokio::test]
async fn a_request_is_one_line_with_the_route_pattern_never_the_path() {
    let (status, echoed, lines) = call("/v1/chats/@private_group?q=secret", Some("01CALLER")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(echoed.as_deref(), Some("01CALLER"));
    assert_eq!(lines.len(), 1);
    let line = &lines[0];
    assert_eq!(line["process"], "http.request");
    assert_eq!(line["route"], "/v1/chats/{reference}");
    assert_eq!(line["method"], "GET");
    assert_eq!(line["status"], 200);
    assert_eq!(line["outcome"], "ok");
    assert_eq!(line["trace"], "01CALLER");
    let text = line.to_string();
    assert!(
        !text.contains("private_group") && !text.contains("secret"),
        "{text}"
    );
}

#[tokio::test]
async fn a_server_error_is_a_failed_process_and_a_new_trace_is_started() {
    let (status, echoed, lines) = call("/boom", None).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let trace = echoed.expect("a trace is always sent back");
    assert_eq!(lines[0]["outcome"], "failed");
    assert_eq!(lines[0]["error"], "HTTP 500");
    assert_eq!(lines[0]["trace"], trace.as_str());
}

#[tokio::test]
async fn health_checks_and_unknown_paths_stay_out_of_the_info_log() {
    let (_, _, health) = call("/healthz", None).await;
    assert!(health.is_empty());
    let (status, _, unknown) = call("/v1/nothing/here", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(unknown[0]["route"], "unmatched");
}
