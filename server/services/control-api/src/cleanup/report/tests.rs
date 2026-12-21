use pretty_assertions::assert_eq;

use super::*;

fn step(target: CleanupTarget, outcome: &str, bytes: u64) -> CleanupStepResult {
    CleanupStepResult {
        target,
        outcome: outcome.to_string(),
        items: 1,
        bytes,
        reason: (outcome == "failed").then(|| "io_error".to_string()),
    }
}

fn result(steps: Vec<CleanupStepResult>) -> CleanupResult {
    CleanupResult {
        outcome: outcome_of(&steps).to_string(),
        steps,
        took_s: 0.0,
        offline_parts: Vec::new(),
    }
}

#[test]
fn the_outcome_is_ok_partial_or_failed() {
    let ok = step(CleanupTarget::Logs, "ok", 0);
    let bad = step(CleanupTarget::Archive, "failed", 0);
    assert_eq!(outcome_of(&[ok.clone(), ok.clone()]), "ok");
    assert_eq!(outcome_of(&[ok, bad.clone()]), "partial");
    assert_eq!(outcome_of(&[bad.clone(), bad]), "failed");
}

#[test]
fn the_summary_names_what_went_and_what_did_not() {
    let text = summary(&result(vec![
        step(CleanupTarget::Logs, "ok", 3 * 1024 * 1024),
        step(CleanupTarget::Archive, "failed", 0),
    ]));
    assert!(text.contains("логи"), "{text}");
    assert!(text.contains("архив переписок"), "{text}");
    assert!(text.contains("частично"), "{text}");
}

#[test]
fn the_summary_of_a_clean_run_counts_megabytes() {
    let text = summary(&result(vec![step(
        CleanupTarget::Backups,
        "ok",
        5 * 1024 * 1024,
    )]));
    assert!(text.contains("резервные копии"));
    assert!(text.contains("5 МБ"), "{text}");
}

#[test]
fn the_summary_carries_no_reason_text_that_could_hold_a_path() {
    let text = summary(&result(vec![step(CleanupTarget::Exports, "failed", 0)]));
    assert!(!text.contains("io_error"));
    assert!(!text.contains('/'));
}

#[test]
fn the_names_are_the_wire_names() {
    assert_eq!(
        names(&[CleanupTarget::Database, CleanupTarget::Exports]),
        vec!["database", "exports"]
    );
}
