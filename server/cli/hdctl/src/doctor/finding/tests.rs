use pretty_assertions::assert_eq;
use serde_json::json;

use super::{Finding, Group, Status, Summary, sorted, summarize};

#[test]
fn a_warning_and_a_problem_carry_their_fix_and_the_others_do_not() {
    let warning = Finding::warning("a", Group::Disk, "t", "d", "do this");
    let problem = Finding::problem("b", Group::Disk, "t", "d", "do that");
    let ok = Finding::ok("c", Group::Disk, "t", "d");
    let skipped = Finding::not_checked("d", Group::Disk, "t", "why");
    assert_eq!(warning.fix.as_deref(), Some("do this"));
    assert_eq!(problem.fix.as_deref(), Some("do that"));
    assert_eq!(ok.fix, None);
    assert_eq!(skipped.fix, None);
    assert_eq!(skipped.status, Status::NotChecked);
}

#[test]
fn the_summary_counts_each_status() {
    let findings = vec![
        Finding::ok("a", Group::Docker, "t", ""),
        Finding::ok("b", Group::Docker, "t", ""),
        Finding::warning("c", Group::Docker, "t", "", "f"),
        Finding::problem("d", Group::Docker, "t", "", "f"),
        Finding::not_checked("e", Group::Docker, "t", "r"),
    ];
    assert_eq!(
        summarize(&findings),
        Summary {
            ok: 2,
            warnings: 1,
            problems: 1,
            not_checked: 1
        }
    );
    assert_eq!(summarize(&[]), Summary::default());
}

#[test]
fn findings_are_grouped_in_print_order_and_keep_their_order_inside_a_group() {
    let findings = vec![
        Finding::ok("clock", Group::Clock, "t", ""),
        Finding::ok("disk.b", Group::Disk, "t", ""),
        Finding::ok("docker", Group::Docker, "t", ""),
        Finding::ok("disk.a", Group::Disk, "t", ""),
    ];
    let order: Vec<&str> = sorted(findings).iter().map(|f| f.check).collect();
    assert_eq!(order, ["docker", "disk.b", "disk.a", "clock"]);
}

#[test]
fn a_finding_serialises_with_snake_case_names() {
    let value = serde_json::to_value(Finding::not_checked(
        "docker.answers",
        Group::ModelCalls,
        "Docker",
        "inside a container",
    ))
    .expect("json");
    assert_eq!(
        value,
        json!({
            "check": "docker.answers", "group": "model_calls", "status": "not_checked",
            "title": "Docker", "detail": "inside a container", "fix": null
        })
    );
}

#[test]
fn every_status_has_a_distinct_label() {
    let labels: Vec<&str> = [
        Status::Ok,
        Status::Warning,
        Status::Problem,
        Status::NotChecked,
    ]
    .iter()
    .map(|status| status.label())
    .collect();
    assert_eq!(labels, ["ok", "warning", "problem", "not checked"]);
}
