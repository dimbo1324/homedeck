use super::CliError;

#[test]
fn exit_codes_follow_the_contract() {
    assert_eq!(CliError::Unauthorized("x".into()).exit_code(), 3);
    assert_eq!(CliError::usage("x").exit_code(), 2);
    assert_eq!(
        CliError::Api {
            code: "c".into(),
            message: "m".into()
        }
        .exit_code(),
        1
    );
    assert_eq!(
        CliError::Transport {
            target: "t".into(),
            reason: "r".into()
        }
        .exit_code(),
        1
    );
    assert_eq!(CliError::other("x").exit_code(), 1);
}

#[test]
fn messages_name_the_problem() {
    assert_eq!(
        CliError::Api {
            code: "conflict".into(),
            message: "busy".into()
        }
        .to_string(),
        "conflict: busy"
    );
    assert_eq!(
        CliError::Transport {
            target: "the agent".into(),
            reason: "timed out".into()
        }
        .to_string(),
        "could not reach the agent: timed out"
    );
    assert_eq!(
        CliError::Unauthorized("no".into()).to_string(),
        "unauthorized: no"
    );
}
