use jiff::Timestamp;
use pretty_assertions::assert_eq;
use serde_json::Value;

use super::{human, json};
use crate::doctor::finding::{Finding, Group};
use crate::layout::Mode;

fn at() -> Timestamp {
    "2026-12-21T19:20:05Z".parse().expect("a timestamp")
}

fn sample() -> Vec<Finding> {
    vec![
        Finding::ok(
            "docker.answers",
            Group::Docker,
            "Docker answers",
            "version 27.3.1",
        ),
        Finding::problem(
            "docker.container",
            Group::Docker,
            "Container litellm",
            "is unhealthy",
            "docker compose logs --tail 50 litellm",
        ),
        Finding::not_checked("disk.volumes", Group::Disk, "Disk space", "no volume found"),
    ]
}

#[test]
fn the_human_report_groups_findings_and_puts_each_fix_under_its_problem() {
    let text = human(at(), Mode::Host, &sample());
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("HomeDeck doctor, 2026-12-2"), "{text}");
    assert!(lines[0].ends_with("run on the host"), "{text}");
    assert_eq!(lines[2], "Docker");
    assert_eq!(lines[3], "  ok           Docker answers: version 27.3.1");
    assert_eq!(lines[4], "  problem      Container litellm: is unhealthy");
    assert_eq!(
        lines[5],
        "               -> docker compose logs --tail 50 litellm"
    );
    assert_eq!(lines[7], "Disk space");
    assert_eq!(lines[8], "  not checked  Disk space: no volume found");
    assert_eq!(
        *lines.last().expect("a last line"),
        "Needs attention: 1 problem, 1 not checked, 1 ok."
    );
}

#[test]
fn the_verdict_says_so_when_nothing_is_wrong() {
    let findings = vec![Finding::ok("a", Group::Clock, "Clock", "in step")];
    let text = human(at(), Mode::Container, &findings);
    assert!(
        text.ends_with("Nothing wrong in what was checked: 1 ok."),
        "{text}"
    );
    assert!(text.contains("run on the container"), "{text}");
}

#[test]
fn warnings_alone_are_not_a_failure_in_the_verdict() {
    let findings = vec![Finding::warning(
        "a",
        Group::Disk,
        "Disk",
        "low",
        "free some",
    )];
    let text = human(at(), Mode::Host, &findings);
    assert!(
        text.ends_with("Works, with warnings: 1 warning, 0 ok."),
        "{text}"
    );
}

#[test]
fn a_long_detail_is_cut_to_one_line() {
    let findings = vec![Finding::ok(
        "a",
        Group::Clock,
        "Clock",
        format!("first\nsecond {}", "x".repeat(400)),
    )];
    let text = human(at(), Mode::Host, &findings);
    let line = text
        .lines()
        .find(|line| line.contains("first"))
        .expect("a line");
    assert!(!line.contains('\n'));
    assert!(line.chars().count() <= 175, "{}", line.chars().count());
    assert!(line.ends_with('…'));
}

#[test]
fn the_json_report_has_a_verdict_a_summary_and_every_finding() {
    let value: Value = serde_json::from_str(&json(at(), Mode::Host, &sample()).expect("json"))
        .expect("valid json");
    assert_eq!(value["ok"], false);
    assert_eq!(value["mode"], "host");
    assert_eq!(value["summary"]["problems"], 1);
    assert_eq!(value["summary"]["not_checked"], 1);
    assert_eq!(value["findings"].as_array().expect("an array").len(), 3);
    assert_eq!(
        value["findings"][1]["fix"],
        "docker compose logs --tail 50 litellm"
    );
    assert_eq!(value["at"], "2026-12-21T19:20:05Z");
}

#[test]
fn the_json_report_is_ok_without_problems() {
    let findings = vec![Finding::warning(
        "a",
        Group::Disk,
        "Disk",
        "low",
        "free some",
    )];
    let value: Value =
        serde_json::from_str(&json(at(), Mode::Container, &findings).expect("json")).expect("json");
    assert_eq!(value["ok"], true);
}
