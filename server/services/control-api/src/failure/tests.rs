use axum::body::to_bytes;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use server_common::CommonError;
use server_common::api::ApiError;
use server_db::DbError;

use super::ApiFailure;

#[test]
fn each_constructor_has_its_status_and_code() {
    let cases = [
        (
            ApiFailure::unauthorized("x"),
            StatusCode::UNAUTHORIZED,
            "unauthorized",
        ),
        (
            ApiFailure::forbidden("x"),
            StatusCode::FORBIDDEN,
            "forbidden",
        ),
        (
            ApiFailure::bad_request("x"),
            StatusCode::BAD_REQUEST,
            "bad_request",
        ),
        (
            ApiFailure::not_found("x"),
            StatusCode::NOT_FOUND,
            "not_found",
        ),
        (ApiFailure::conflict("x"), StatusCode::CONFLICT, "conflict"),
        (
            ApiFailure::confirmation_required("trimming"),
            StatusCode::CONFLICT,
            "confirmation_required",
        ),
        (
            ApiFailure::collector_unavailable(),
            StatusCode::SERVICE_UNAVAILABLE,
            "collector_unavailable",
        ),
        (
            ApiFailure::upstream("x"),
            StatusCode::BAD_GATEWAY,
            "upstream",
        ),
        (
            ApiFailure::too_large(),
            StatusCode::PAYLOAD_TOO_LARGE,
            "bad_request",
        ),
        (
            ApiFailure::internal("boom"),
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
        ),
    ];
    for (failure, status, code) in cases {
        assert_eq!(failure.status(), status);
        assert_eq!(failure.code(), code);
    }
}

#[test]
fn a_confirmation_failure_names_the_action_and_the_flag() {
    let failure = ApiFailure::confirmation_required("deleting a chat");
    assert!(failure.message().contains("deleting a chat"));
    assert!(failure.message().contains("confirm"));
}

#[test]
fn an_internal_failure_hides_its_cause() {
    let failure = ApiFailure::internal("password=hunter2 in the connection string");
    assert_eq!(failure.message(), "internal error");
}

#[tokio::test]
async fn the_response_body_is_an_api_error() {
    let response = ApiFailure::not_found("no such digest").into_response();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let bytes = to_bytes(response.into_body(), 1 << 16)
        .await
        .expect("a body");
    let body: ApiError = serde_json::from_slice(&bytes).expect("an ApiError");
    assert_eq!(body.code, "not_found");
    assert_eq!(body.message, "no such digest");
}

#[test]
fn database_errors_map_by_kind() {
    assert_eq!(
        ApiFailure::from(DbError::NotFound("x".into())).status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ApiFailure::from(DbError::Invalid("x".into())).status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        ApiFailure::from(DbError::Config("x".into())).status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
}

#[test]
fn bus_errors_are_an_upstream_failure_and_codec_errors_are_internal() {
    assert_eq!(
        ApiFailure::from(CommonError::Bus("down".into())).status(),
        StatusCode::BAD_GATEWAY
    );
    let request = CommonError::Request {
        subject: "s".into(),
        reason: "r".into(),
    };
    assert_eq!(ApiFailure::from(request).status(), StatusCode::BAD_GATEWAY);
    let codec = serde_json::from_str::<u8>("x").expect_err("a parse error");
    assert_eq!(
        ApiFailure::from(CommonError::Codec(codec)).status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
}

#[test]
fn io_errors_are_internal() {
    let failure = ApiFailure::from(std::io::Error::other("disk"));
    assert_eq!(failure.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(failure.message(), "internal error");
}
