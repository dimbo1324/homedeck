//! `homedeck assistant` with the demo profile: a conversation with no key and no network.

use crate::knowledge::archive;
use crate::{Sandbox, json, stderr, stdout};

fn ask(sandbox: &Sandbox, root: &str, question: &str, extra: &[&str]) -> std::process::Output {
    let mut args = vec!["assistant", "ask", question, "--archive", root, "--json"];
    args.extend_from_slice(extra);
    sandbox.run(&args)
}

#[test]
fn the_profiles_start_on_the_demo() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["assistant", "profiles", "--json"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let payload = json(&output);
    let demo = payload["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "demo")
        .expect("a demo profile");
    assert_eq!(demo["active"], true);
    assert_eq!(demo["cloud"], false);
    assert_eq!(demo["key_required"], false);
}

#[test]
fn a_demo_question_is_answered_from_the_archive_with_checked_sources() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox).display().to_string();
    let output = ask(
        &sandbox,
        &root,
        "Which bank is open?",
        &["--period", "2026-11"],
    );
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let payload = json(&output);
    assert_eq!(payload["command"], "assistant-ask");
    assert_eq!(payload["profile"], "demo");
    assert_eq!(payload["period_required"], false);
    let text = payload["text"].as_str().unwrap();
    assert!(text.contains("[c:-1001000000001:1]"), "{text}");
    let citations = payload["citations"].as_array().unwrap();
    assert!(!citations.is_empty());
    assert!(citations.iter().all(|c| c["verified"] == true));
    assert!(!stdout(&output).contains("Ana"), "no sender names");
}

#[test]
fn a_question_without_a_period_asks_for_one_and_a_follow_up_answers() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox).display().to_string();
    let first = json(&ask(&sandbox, &root, "Which bank is open?", &[]));
    assert_eq!(first["period_required"], true);
    let conversation = first["conversation_id"].as_str().unwrap().to_string();
    let second = ask(
        &sandbox,
        &root,
        "bank",
        &["--period", "2026-11", "--conversation", &conversation],
    );
    assert_eq!(second.status.code(), Some(0), "{}", stderr(&second));
    let second = json(&second);
    assert_eq!(second["conversation_id"], conversation.as_str());
    assert_eq!(second["period_required"], false);
}

#[test]
fn a_cloud_profile_is_refused_while_the_integration_is_off() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox).display().to_string();
    let output = ask(
        &sandbox,
        &root,
        "bank",
        &["--profile", "groq", "--period", "7d"],
    );
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("switched off"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_unknown_profile_is_named_in_the_error() {
    let sandbox = Sandbox::new();
    let root = archive(&sandbox).display().to_string();
    let output = ask(&sandbox, &root, "bank", &["--profile", "nope"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("nope"));
}

#[test]
fn a_key_belongs_to_a_valid_profile_id_only() {
    let sandbox = Sandbox::new();
    let output = sandbox.run(&["key", "--profile", "../x", "status"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("profile id"));
    let both = sandbox.run(&[
        "key",
        "--profile",
        "groq",
        "--provider",
        "anthropic",
        "status",
    ]);
    assert_eq!(both.status.code(), Some(2));
}
