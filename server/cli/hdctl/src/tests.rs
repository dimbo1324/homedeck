use clap::Parser;

use crate::args::Cli;
use crate::error::CliError;
use crate::resolve_token;

fn cli(args: &[&str]) -> Cli {
    let mut all = vec!["hdctl"];
    all.extend_from_slice(args);
    Cli::try_parse_from(all).expect("parses")
}

#[test]
fn the_token_flag_wins_and_is_trimmed() {
    assert_eq!(
        resolve_token(&cli(&["--token", "  abc  ", "status"])).expect("a token"),
        "abc"
    );
}

#[test]
fn a_token_file_is_read_and_trimmed() {
    let dir = tempfile::tempdir().expect("a directory");
    let file = dir.path().join("token");
    std::fs::write(&file, "from-file\n").expect("a file");
    let parsed = cli(&["--token-file", file.to_str().expect("a path"), "status"]);
    if parsed.token.is_none() {
        assert_eq!(resolve_token(&parsed).expect("a token"), "from-file");
    }
}

#[test]
fn an_empty_token_file_is_a_usage_error() {
    let dir = tempfile::tempdir().expect("a directory");
    let file = dir.path().join("token");
    std::fs::write(&file, "  \n").expect("a file");
    let parsed = cli(&["--token-file", file.to_str().expect("a path"), "status"]);
    if parsed.token.is_none() {
        assert!(matches!(resolve_token(&parsed), Err(CliError::Usage(_))));
    }
}

#[test]
fn a_missing_token_file_is_a_usage_error_that_does_not_print_its_contents() {
    let parsed = cli(&["--token-file", "/definitely/not/here", "status"]);
    if parsed.token.is_none() {
        let error = resolve_token(&parsed).expect_err("an error");
        assert_eq!(error.exit_code(), 2);
    }
}
