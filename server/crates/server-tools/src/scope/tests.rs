use super::*;

#[test]
fn like_wildcards_and_the_escape_are_escaped() {
    assert_eq!(escape_like("100%_sure\\"), "100\\%\\_sure\\\\");
    assert_eq!(escape_like("plain"), "plain");
    assert_eq!(escape_like("чат"), "чат");
}
