use jiff::Timestamp;
use pretty_assertions::assert_eq;
use serde_json::Value;

use super::{Outcome, Step, Verdict, human, json, sentence, verdict};

fn at() -> Timestamp {
    "2026-12-21T19:20:05Z".parse().expect("a timestamp")
}

fn step(title: &str, outcome: Outcome) -> Step {
    Step {
        title: title.to_string(),
        outcome,
    }
}

fn all_ok() -> Vec<Step> {
    vec![
        step("Reach the system", Outcome::Passed("answers".to_string())),
        step("Clean up", Outcome::Passed("nothing left".to_string())),
    ]
}

#[test]
fn when_everything_passes_the_verdict_is_all_works() {
    assert_eq!(
        verdict(&all_ok()),
        Verdict::AllWorks {
            skipped: Vec::new()
        }
    );
    assert_eq!(sentence(&verdict(&all_ok())), "All works.");
}

#[test]
fn a_skipped_step_is_named_with_its_reason_and_is_not_a_failure() {
    let mut steps = all_ok();
    steps.insert(
        1,
        step(
            "Ask the agent",
            Outcome::Skipped("no model provider key is filled in".to_string()),
        ),
    );
    let verdict = verdict(&steps);
    assert!(matches!(verdict, Verdict::AllWorks { .. }));
    let text = sentence(&verdict);
    assert!(text.starts_with("All works."), "{text}");
    assert!(
        text.contains("Ask the agent (no model provider key is filled in)"),
        "{text}"
    );
}

#[test]
fn the_first_failure_is_where_it_broke_and_carries_the_fix() {
    let steps = vec![
        step("Reach the system", Outcome::Passed("answers".to_string())),
        step(
            "Wait for the index",
            Outcome::failed("the indexer is down", "docker compose up -d indexer"),
        ),
        step(
            "Search in Russian",
            Outcome::NotRun("an earlier step failed".to_string()),
        ),
        step(
            "Clean up",
            Outcome::failed("rows were left", "run it again"),
        ),
    ];
    assert_eq!(
        verdict(&steps),
        Verdict::Broke {
            step: "Wait for the index".to_string(),
            what: "the indexer is down".to_string(),
            fix: "docker compose up -d indexer".to_string(),
        }
    );
    assert_eq!(
        sentence(&verdict(&steps)),
        "It broke at \"Wait for the index\": the indexer is down\nWhat to do: docker compose up -d indexer"
    );
}

#[test]
fn the_human_report_lists_every_step_and_puts_a_fix_under_its_failure() {
    let steps = vec![
        step("Reach the system", Outcome::Passed("answers".to_string())),
        step(
            "Wait for the index",
            Outcome::failed("not indexed", "look at the indexer"),
        ),
        step(
            "Clean up",
            Outcome::NotRun("nothing was written".to_string()),
        ),
    ];
    let text = human(at(), &steps);
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("HomeDeck check, 2026-12-2"), "{text}");
    assert!(
        lines[2].starts_with("  ok        Reach the system"),
        "{text}"
    );
    assert!(
        lines[3].starts_with("  failed    Wait for the index"),
        "{text}"
    );
    assert!(
        lines[4].trim_start().starts_with("-> look at the indexer"),
        "{text}"
    );
    assert!(lines[5].starts_with("  not run   Clean up"), "{text}");
    assert!(text.ends_with("What to do: look at the indexer"), "{text}");
}

#[test]
fn a_long_detail_is_cut_to_one_line() {
    let steps = vec![step(
        "Search in Russian",
        Outcome::Passed(format!("first\nsecond {}", "x".repeat(400))),
    )];
    let text = human(at(), &steps);
    let line = text
        .lines()
        .find(|line| line.contains("first"))
        .expect("a line");
    assert!(line.chars().count() < 200);
    assert!(line.ends_with('…'));
}

#[test]
fn the_json_report_has_the_verdict_the_break_and_every_step() {
    let steps = vec![
        step("Reach the system", Outcome::Passed("answers".to_string())),
        step(
            "Wait for the index",
            Outcome::failed("not indexed", "look at the indexer"),
        ),
        step(
            "Ask the agent",
            Outcome::NotRun("an earlier step failed".to_string()),
        ),
    ];
    let value: Value = serde_json::from_str(&json(at(), &steps).expect("json")).expect("valid");
    assert_eq!(value["ok"], false);
    assert_eq!(value["verdict"], "broke");
    assert_eq!(value["broke_at"], "Wait for the index");
    assert_eq!(value["steps"].as_array().expect("an array").len(), 3);
    assert_eq!(value["steps"][1]["status"], "failed");
    assert_eq!(value["steps"][1]["fix"], "look at the indexer");
    assert_eq!(value["steps"][2]["status"], "not_run");
    assert_eq!(value["at"], "2026-12-21T19:20:05Z");
}

#[test]
fn the_json_report_of_a_working_system_is_ok_with_skips_listed() {
    let mut steps = all_ok();
    steps.push(step(
        "Ask the agent",
        Outcome::Skipped("no key".to_string()),
    ));
    let value: Value = serde_json::from_str(&json(at(), &steps).expect("json")).expect("valid");
    assert_eq!(value["ok"], true);
    assert_eq!(value["verdict"], "all_works");
    assert_eq!(value["broke_at"], Value::Null);
    assert_eq!(value["steps"][2]["status"], "skipped");
}
