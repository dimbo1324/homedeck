use axum::http::StatusCode;

use super::library_failure;

#[test]
fn a_duplicate_library_entry_is_a_conflict() {
    let failure = library_failure("'@uy_bancos' is already in the library".to_string());
    assert_eq!(failure.status(), StatusCode::CONFLICT);
}

#[test]
fn any_other_library_problem_is_a_bad_request_that_keeps_its_message() {
    let failure = library_failure("the reference must not be empty".to_string());
    assert_eq!(failure.status(), StatusCode::BAD_REQUEST);
    assert!(failure.message().contains("must not be empty"));
}
