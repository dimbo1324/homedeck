use super::*;

const CHILD_FLAG: &str = "HDTEST_SECRET_CHILD";

#[test]
fn debug_and_display_never_show_the_value() {
    let secret = SecretString::new("hunter2-very-secret");
    assert!(!format!("{secret:?}").contains("hunter2"));
    assert!(!format!("{secret}").contains("hunter2"));
    assert_eq!(secret.expose(), "hunter2-very-secret");
    assert!(!secret.is_empty());
    assert!(SecretString::new("").is_empty());
}

#[test]
fn a_struct_holding_a_secret_does_not_leak_it_through_debug() {
    #[derive(Debug)]
    #[allow(dead_code)]
    struct Holder {
        token: SecretString,
    }
    let shown = format!(
        "{:?}",
        Holder {
            token: SecretString::new("abc123")
        }
    );
    assert!(!shown.contains("abc123"));
}

#[test]
fn a_secret_that_is_not_configured_is_none_or_a_named_error() {
    assert!(
        read_optional_secret("hdtest_surely_missing")
            .unwrap()
            .is_none()
    );
    let error = read_secret("hdtest_surely_missing")
        .unwrap_err()
        .to_string();
    assert!(error.contains("hdtest_surely_missing"), "{error}");
    assert!(error.contains("HDTEST_SURELY_MISSING"), "{error}");
}

#[test]
fn the_variable_name_is_the_upper_case_secret_name() {
    assert_eq!(env_name("pg_password"), "PG_PASSWORD");
    assert_eq!(env_name("my-secret.x"), "MY_SECRET_X");
}

#[test]
fn an_environment_variable_is_the_last_resort_and_is_trimmed() {
    // PATH exists in every environment this runs in.
    let value = read_optional_secret("path").unwrap().expect("PATH is set");
    assert_eq!(value.expose(), value.expose().trim());
    assert!(!value.is_empty());
}

fn run_child(scenario: &str, vars: &[(&str, &str)]) -> bool {
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command.args([
        "--exact",
        "secret::tests::child_probe",
        "--nocapture",
        "--test-threads=1",
    ]);
    command.env(CHILD_FLAG, scenario);
    for (name, value) in vars {
        command.env(name, value);
    }
    command.status().unwrap().success()
}

#[test]
fn a_file_beats_the_environment() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("secret");
    std::fs::write(&file, "from-file\n").unwrap();
    assert!(run_child(
        "file_beats_env",
        &[
            ("HDTEST_PRECEDENCE_FILE", file.to_str().unwrap()),
            ("HDTEST_PRECEDENCE", "from-env")
        ]
    ));
}

#[test]
fn the_environment_alone_is_enough() {
    assert!(run_child(
        "env_only",
        &[("HDTEST_PRECEDENCE", "  from-env  ")]
    ));
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_not_a_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("nope");
    assert!(run_child(
        "unreadable_file",
        &[
            ("HDTEST_PRECEDENCE_FILE", missing.to_str().unwrap()),
            ("HDTEST_PRECEDENCE", "from-env")
        ]
    ));
}

#[test]
fn child_probe() {
    let Ok(scenario) = std::env::var(CHILD_FLAG) else {
        return;
    };
    match scenario.as_str() {
        "file_beats_env" => assert_eq!(
            read_secret("hdtest_precedence").unwrap().expose(),
            "from-file"
        ),
        "env_only" => assert_eq!(
            read_secret("hdtest_precedence").unwrap().expose(),
            "from-env"
        ),
        "unreadable_file" => assert!(matches!(
            read_optional_secret("hdtest_precedence"),
            Err(CommonError::ReadFile { .. })
        )),
        other => panic!("unknown scenario {other}"),
    }
}
