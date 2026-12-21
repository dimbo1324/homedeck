use axum::http::StatusCode;

use super::*;

#[test]
fn every_error_has_a_status_and_an_api_code() {
    for (error, status, code) in [
        (
            AgentError::BadRequest("x".into()),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            AgentError::NotFound("x".into()),
            StatusCode::NOT_FOUND,
            "not_found",
        ),
        (
            AgentError::Upstream("x".into()),
            StatusCode::SERVICE_UNAVAILABLE,
            "upstream",
        ),
        (
            AgentError::Timeout(60),
            StatusCode::GATEWAY_TIMEOUT,
            "upstream",
        ),
        (
            AgentError::ShuttingDown,
            StatusCode::SERVICE_UNAVAILABLE,
            "upstream",
        ),
        (
            AgentError::Internal("x".into()),
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
        ),
    ] {
        assert_eq!(error.status(), status);
        assert_eq!(error.code(), code);
    }
}

#[test]
fn a_tool_error_maps_to_the_matching_agent_error() {
    assert!(matches!(
        AgentError::from(ToolError::invalid("x")),
        AgentError::BadRequest(_)
    ));
    assert!(matches!(
        AgentError::from(ToolError::not_found("x")),
        AgentError::NotFound(_)
    ));
    assert!(matches!(
        AgentError::from(ToolError::unavailable("x")),
        AgentError::Upstream(_)
    ));
    assert!(matches!(
        AgentError::from(ToolError::Internal("x".into())),
        AgentError::Internal(_)
    ));
}

#[test]
fn a_database_error_never_shows_its_text() {
    let error = AgentError::from(sqlx::Error::RowNotFound);
    assert_eq!(error.to_string(), "database error");
    let from_tool = AgentError::from(ToolError::Db(sqlx::Error::RowNotFound));
    assert_eq!(from_tool.to_string(), "database error");
}

#[test]
fn the_timeout_names_the_limit() {
    assert_eq!(
        AgentError::Timeout(60).to_string(),
        "the answer took longer than 60 s"
    );
}

#[tokio::test]
async fn the_response_is_the_api_error_json() {
    let response = AgentError::NotFound("there is no such conversation".into()).into_response();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let bytes = axum::body::to_bytes(response.into_body(), 10_000)
        .await
        .unwrap();
    let body: ApiError = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body.code, "not_found");
    assert_eq!(body.message, "there is no such conversation");
}

#[test]
fn a_refused_paid_call_is_an_upstream_error_that_names_the_limit() {
    let refusal = server_common::spending::Refusal::LimitReached {
        alias: "smart".into(),
        used: 10,
        limit: 10,
    };
    let error = AgentError::from(server_common::CommonError::Spending(refusal));
    assert!(matches!(error, AgentError::Upstream(_)));
    assert!(error.to_string().contains("daily token limit"), "{error}");
}
