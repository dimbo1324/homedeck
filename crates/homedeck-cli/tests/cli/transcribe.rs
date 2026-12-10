//! `homedeck transcribe`: argument errors, exit codes and messages for a machine with no
//! engine, through the real binary. The network subcommand (`updates`) is not run here.

use super::*;

fn empty_tools() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn transcribe(sandbox: &Sandbox, args: &[&str]) -> Output {
    let mut full = vec!["transcribe"];
    full.extend_from_slice(args);
    sandbox.run(&full)
}

#[test]
fn a_run_without_a_language_or_without_paths_is_a_usage_error() {
    let sandbox = Sandbox::new();
    let missing_language = transcribe(&sandbox, &["run", "a.mp3"]);
    assert_eq!(code(&missing_language), 2, "{}", stderr(&missing_language));
    assert!(stderr(&missing_language).contains("--language"));
    assert!(stdout(&missing_language).is_empty());

    let missing_paths = transcribe(&sandbox, &["run", "-l", "ru"]);
    assert_eq!(code(&missing_paths), 2, "{}", stderr(&missing_paths));
}

#[test]
fn invalid_flag_values_are_usage_errors() {
    let sandbox = Sandbox::new();
    for args in [
        &["run", "a.mp3", "-l", "ru", "-j", "many"][..],
        &["run", "a.mp3", "-l", "ru", "--formats", "docx"],
        &["run", "a.mp3", "-l", "ru", "--document-language", "de"],
        &[
            "run",
            "a.mp3",
            "-l",
            "ru",
            "--speakers",
            "2",
            "--no-speakers",
        ],
        &["rollback"],
        &["unknown"],
    ] {
        let output = transcribe(&sandbox, args);
        assert_eq!(code(&output), 2, "{args:?}: {}", stderr(&output));
    }
}

#[test]
fn bare_transcribe_asks_for_a_subcommand() {
    let sandbox = Sandbox::new();
    let output = transcribe(&sandbox, &[]);
    assert_eq!(code(&output), 2);
    assert!(stderr(&output).to_lowercase().contains("usage"));
}

#[test]
fn help_for_every_subcommand_exits_zero() {
    let sandbox = Sandbox::new();
    for sub in ["run", "status", "updates", "rollback"] {
        let output = transcribe(&sandbox, &[sub, "--help"]);
        assert_eq!(code(&output), 0, "{sub}: {}", stderr(&output));
        assert!(stdout(&output).contains("--tools") || stdout(&output).contains("--language"));
    }
}

#[test]
fn status_of_an_empty_tools_folder_succeeds_and_says_it_is_not_ready() {
    let sandbox = Sandbox::new();
    let tools = empty_tools();
    let tools_arg = tools.path().display().to_string();

    let human = transcribe(&sandbox, &["status", "--tools", &tools_arg]);
    assert_eq!(code(&human), 0, "{}", stderr(&human));
    assert!(stdout(&human).contains(&tools_arg), "{}", stdout(&human));
    assert!(stdout(&human).contains("Not ready"), "{}", stdout(&human));

    let machine = transcribe(&sandbox, &["--json", "status", "--tools", &tools_arg]);
    assert_eq!(code(&machine), 0, "{}", stderr(&machine));
    let payload = json(&machine);
    assert_eq!(payload["command"], "transcribe_status");
    assert_eq!(payload["ready"], false);
    assert_eq!(payload["tools_dir"], tools_arg.as_str());
    assert!(payload["schema_version"].is_u64());
}

#[test]
fn a_run_with_no_engine_fails_with_exit_one_and_names_the_problem() {
    let sandbox = Sandbox::new();
    let tools = empty_tools();
    let recordings = tempfile::tempdir().unwrap();
    let recording = recordings.path().join("talk.mp3");
    std::fs::write(&recording, b"not audio").unwrap();

    let output = transcribe(
        &sandbox,
        &[
            "run",
            &recording.display().to_string(),
            "-l",
            "ru",
            "--tools",
            &tools.path().display().to_string(),
            "--out",
            &sandbox.out().display().to_string(),
        ],
    );
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(
        stderr(&output).starts_with("error: "),
        "{}",
        stderr(&output)
    );
    assert!(stdout(&output).is_empty());
    assert!(!stderr(&output).contains("panicked"));
}

#[test]
fn a_dry_run_with_no_tools_is_refused_the_same_way_and_writes_nothing() {
    let sandbox = Sandbox::new();
    let tools = empty_tools();
    let destination = sandbox.out().join("results");

    let output = transcribe(
        &sandbox,
        &[
            "run",
            "talk.mp3",
            "-l",
            "ru",
            "--dry-run",
            "--tools",
            &tools.path().display().to_string(),
            "--out",
            &destination.display().to_string(),
        ],
    );
    assert_eq!(code(&output), 1, "{}", stderr(&output));
    assert!(!destination.exists());
}

#[test]
fn invalid_values_the_crate_checks_are_refused_with_exit_one_and_a_message() {
    let sandbox = Sandbox::new();
    let tools = empty_tools();
    let tools_arg = tools.path().display().to_string();
    let out = sandbox.out().display().to_string();
    let base = |extra: &[&str]| {
        let mut args = vec!["run", "talk.mp3", "--tools", &tools_arg, "--out", &out];
        args.extend_from_slice(extra);
        args.iter().map(ToString::to_string).collect::<Vec<_>>()
    };
    let cases: [(&[&str], &str); 4] = [
        (&["-l", "russian"], "two lowercase Latin letters"),
        (&["-l", "ru", "-j", "0"], "between 1 and 10"),
        (&["-l", "ru", "-j", "11"], "between 1 and 10"),
        (
            &["-l", "ru", "--hotwords", "no-such-terms.txt"],
            "hotwords file does not exist",
        ),
    ];
    for (extra, message) in cases {
        let args = base(extra);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = transcribe(&sandbox, &refs);
        assert_eq!(code(&output), 1, "{extra:?}: {}", stderr(&output));
        assert!(
            stderr(&output).contains(message),
            "{extra:?}: {}",
            stderr(&output)
        );
    }
}

#[test]
fn an_error_in_json_mode_is_one_object_on_stderr_and_nothing_on_stdout() {
    let sandbox = Sandbox::new();
    let tools = empty_tools();
    let output = transcribe(
        &sandbox,
        &[
            "--json",
            "run",
            "talk.mp3",
            "-l",
            "russian",
            "--tools",
            &tools.path().display().to_string(),
            "--out",
            &sandbox.out().display().to_string(),
        ],
    );
    assert_eq!(code(&output), 1);
    assert!(stdout(&output).is_empty());
    let error: serde_json::Value = serde_json::from_str(&stderr(&output)).unwrap();
    assert!(error["error"].as_str().unwrap().contains("Latin letters"));
}

#[test]
fn a_relative_destination_is_resolved_not_refused() {
    let sandbox = Sandbox::new();
    let tools = empty_tools();
    let output = transcribe(
        &sandbox,
        &[
            "run",
            "talk.mp3",
            "-l",
            "ru",
            "-j",
            "0",
            "--tools",
            &tools.path().display().to_string(),
            "--out",
            "relative-results",
        ],
    );
    assert_eq!(code(&output), 1);
    assert!(
        stderr(&output).contains("between 1 and 10"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn rolling_back_with_nothing_to_roll_back_fails_with_exit_one() {
    let sandbox = Sandbox::new();
    let tools = empty_tools();
    let tools_arg = tools.path().display().to_string();
    for target in ["engine-gpu", "engine-cpu", "some-model"] {
        let output = transcribe(&sandbox, &["rollback", target, "--tools", &tools_arg]);
        assert_eq!(code(&output), 1, "{target}: {}", stderr(&output));
        assert!(
            stderr(&output).contains("nothing to roll back"),
            "{target}: {}",
            stderr(&output)
        );
        assert!(stdout(&output).is_empty());
    }
}
