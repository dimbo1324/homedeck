use super::*;

#[test]
fn a_failure_displays_as_its_code_and_not_its_words() {
    let reason = Reason(ToolError::invalid("a secret phrase the caller wrote"));
    assert_eq!(reason.to_string(), "bad_request");
}
