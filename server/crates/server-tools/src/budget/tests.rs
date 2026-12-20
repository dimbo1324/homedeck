use serde_json::{Value, json};

use super::*;
use crate::context::SourceInfo;

fn source(chat_id: i64, msg_id: i64) -> SourceInfo {
    SourceInfo {
        chat_id,
        msg_id,
        chat_title: "t".to_string(),
        date: "2026-12-20T10:00:00Z".parse().unwrap(),
        link: None,
        snippet: "s".to_string(),
    }
}

fn config(tokens: usize, max_chars: usize) -> (SearchConfig, AgentConfig) {
    (
        SearchConfig {
            max_chars_per_result: max_chars,
            ..SearchConfig::default()
        },
        AgentConfig {
            tool_output_token_budget: tokens,
            ..AgentConfig::default()
        },
    )
}

fn hits(count: i64) -> Vec<Value> {
    (1..=count)
        .map(|n| json!({ "ref": format!("[c:1:{n}]"), "snippet": "x".repeat(100) }))
        .collect()
}

#[test]
fn a_small_answer_is_untouched() {
    let (search, agent) = config(6000, 1500);
    let mut outcome = ToolOutcome::new(json!({ "hits": hits(2) }));
    finalize(&mut outcome, &search, &agent);
    assert!(!outcome.truncated);
    assert!(outcome.value.get("truncated").is_none());
    assert_eq!(outcome.value["hits"].as_array().unwrap().len(), 2);
}

#[test]
fn a_string_over_the_per_result_limit_is_cut_and_the_answer_says_so() {
    let (search, agent) = config(6000, 50);
    let mut outcome = ToolOutcome::new(json!({ "text": "y".repeat(200), "short": "ok" }));
    finalize(&mut outcome, &search, &agent);
    assert!(outcome.truncated);
    assert_eq!(outcome.value["text"].as_str().unwrap().chars().count(), 51);
    assert!(outcome.value["text"].as_str().unwrap().ends_with('…'));
    assert_eq!(outcome.value["short"], "ok");
    assert_eq!(outcome.value["truncated"], true);
    assert!(outcome.value["note"].as_str().unwrap().contains("cut"));
}

#[test]
fn an_answer_over_the_token_budget_loses_the_tail_of_its_longest_list() {
    let (search, agent) = config(500, 1500);
    let mut outcome = ToolOutcome::new(json!({ "hits": hits(100), "notes": ["keep", "me"] }));
    finalize(&mut outcome, &search, &agent);
    assert!(outcome.truncated);
    let kept = outcome.value["hits"].as_array().unwrap().len();
    assert!((1..100).contains(&kept), "{kept}");
    assert_eq!(outcome.value["notes"], json!(["keep", "me"]));
    assert_eq!(outcome.value["hits"][0]["ref"], "[c:1:1]");
    assert!(
        serde_json::to_string(&outcome.value)
            .unwrap()
            .chars()
            .count()
            <= 500 * 4 + 200
    );
}

#[test]
fn sources_are_cut_down_to_the_messages_that_are_still_in_the_answer() {
    let (search, agent) = config(500, 1500);
    let mut outcome = ToolOutcome::new(json!({ "hits": hits(100) }))
        .with_sources((1..=100).map(|n| source(1, n)).collect());
    finalize(&mut outcome, &search, &agent);
    let kept = outcome.value["hits"].as_array().unwrap().len();
    assert_eq!(outcome.sources.len(), kept);
    let shown = serde_json::to_string(&outcome.value).unwrap();
    assert!(outcome.sources.iter().all(|s| shown.contains(&s.marker())));
}

#[test]
fn the_chats_of_the_answer_are_the_sources_and_the_tools_own_list_without_repeats() {
    let (search, agent) = config(6000, 1500);
    let mut outcome =
        ToolOutcome::new(json!({ "hits": [{ "ref": "[c:7:1]" }, { "ref": "[c:3:2]" }] }))
            .with_sources(vec![source(7, 1), source(3, 2), source(7, 9)])
            .with_chats(vec![5, 3]);
    finalize(&mut outcome, &search, &agent);
    assert_eq!(outcome.sources.len(), 2);
    assert_eq!(outcome.chats, [3, 5, 7]);
}

#[test]
fn one_huge_string_is_shortened_when_there_is_no_list_to_trim() {
    let (search, agent) = config(100, 1500);
    let mut outcome = ToolOutcome::new(json!({ "text": "z".repeat(1400) }));
    finalize(&mut outcome, &search, &agent);
    assert!(outcome.truncated);
    assert!(outcome.value["text"].as_str().unwrap().chars().count() < 400);
}

#[test]
fn what_cannot_be_shortened_becomes_an_explicit_error() {
    let (search, agent) = config(5, 1500);
    let many: serde_json::Map<String, Value> =
        (0..50).map(|n| (format!("k{n}"), json!(n))).collect();
    let mut outcome = ToolOutcome::new(Value::Object(many));
    finalize(&mut outcome, &search, &agent);
    assert!(outcome.truncated);
    assert_eq!(outcome.value["error"], "output_too_large");
}
