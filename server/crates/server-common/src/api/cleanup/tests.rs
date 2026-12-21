use serde_json::json;

use super::*;

#[test]
fn a_target_is_named_in_snake_case_and_parsed_back() {
    for target in CleanupTarget::ALL {
        let value = serde_json::to_value(target).unwrap();
        assert_eq!(value, json!(target.as_str()));
        assert_eq!(CleanupTarget::parse(target.as_str()), Some(target));
        assert!(!target.effect().is_empty());
    }
    assert_eq!(CleanupTarget::parse(" logs "), Some(CleanupTarget::Logs));
    assert_eq!(CleanupTarget::parse("everything"), None);
}

#[test]
fn the_phrase_is_accepted_in_any_case_with_any_spacing_and_without_the_dots_of_yo() {
    for typed in [
        "УДАЛИТЬ ВСЁ",
        "удалить всё",
        "  Удалить   Всё ",
        "УДАЛИТЬ ВСЕ",
        "удалить все",
    ] {
        assert!(phrase_matches(typed), "{typed}");
    }
}

#[test]
fn a_wrong_or_partial_phrase_is_refused() {
    for typed in [
        "",
        "УДАЛИТЬ",
        "ВСЁ",
        "удалить всё!",
        "yes",
        "УДАЛИТЬВСЁ",
        "ДА",
    ] {
        assert!(!phrase_matches(typed), "{typed}");
    }
}

#[test]
fn a_request_with_an_unknown_target_does_not_parse() {
    let bad = serde_json::from_value::<CleanupPrepareRequest>(json!({ "targets": ["nothing"] }));
    assert!(bad.is_err());
    let good: CleanupPrepareRequest =
        serde_json::from_value(json!({ "targets": ["database", "logs"] })).unwrap();
    assert_eq!(
        good.targets,
        vec![CleanupTarget::Database, CleanupTarget::Logs]
    );
}

#[test]
fn a_run_request_needs_only_its_token() {
    let request: CleanupRunRequest = serde_json::from_value(json!({ "token": "t" })).unwrap();
    assert_eq!(request.phrase, None);
}

#[test]
fn a_result_round_trips() {
    let result = CleanupResult {
        outcome: "partial".into(),
        steps: vec![CleanupStepResult {
            target: CleanupTarget::Archive,
            outcome: "failed".into(),
            items: 0,
            bytes: 0,
            reason: Some("collector_unavailable".into()),
        }],
        took_s: 1.5,
        offline_parts: vec![2],
    };
    let value = serde_json::to_value(&result).unwrap();
    assert_eq!(value["steps"][0]["target"], "archive");
    let back: CleanupResult = serde_json::from_value(value).unwrap();
    assert_eq!(back.steps, result.steps);
}

#[test]
fn a_plan_and_a_result_from_before_parts_still_read() {
    let result: CleanupResult =
        serde_json::from_value(json!({ "outcome": "ok", "steps": [], "took_s": 0.0 })).unwrap();
    assert!(result.offline_parts.is_empty());
}
