use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::middleware::from_fn_with_state;
use axum::routing::get;
use tower::ServiceExt;

use super::*;

fn bearer(token: &str) -> Bearer {
    Bearer::new(SecretString::new(token))
}

fn guarded(token: &str) -> Router {
    Router::new()
        .route("/x", get(|| async { "ok" }))
        .route_layer(from_fn_with_state(bearer(token), require))
}

async fn status(router: Router, header: Option<&str>) -> StatusCode {
    let mut request = Request::builder().uri("/x");
    if let Some(value) = header {
        request = request.header("authorization", value);
    }
    router
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status()
}

#[test]
fn only_the_exact_token_is_accepted() {
    let bearer = bearer("s3cret-token");
    assert!(bearer.accepts("s3cret-token"));
    assert!(!bearer.accepts("s3cret-tokeN"));
    assert!(!bearer.accepts("s3cret-toke"));
    assert!(!bearer.accepts("s3cret-token-and-more"));
    assert!(!bearer.accepts(""));
}

#[test]
fn an_empty_configured_token_accepts_nothing() {
    assert!(!bearer("").accepts(""));
}

#[tokio::test]
async fn a_request_without_the_header_is_refused() {
    assert_eq!(status(guarded("t"), None).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_wrong_or_malformed_header_is_refused() {
    for header in ["Bearer wrong", "Basic t", "bearer t", "t", "Bearer "] {
        assert_eq!(
            status(guarded("t"), Some(header)).await,
            StatusCode::UNAUTHORIZED,
            "{header}"
        );
    }
}

#[tokio::test]
async fn the_right_token_passes() {
    assert_eq!(status(guarded("t"), Some("Bearer t")).await, StatusCode::OK);
}

#[tokio::test]
async fn the_refusal_is_an_api_error_body_that_does_not_echo_the_token() {
    let response = guarded("t")
        .oneshot(
            Request::builder()
                .uri("/x")
                .header("authorization", "Bearer guess")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(response.into_body(), 10_000)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(text.contains("\"code\":\"unauthorized\""));
    assert!(!text.contains("guess"));
}
