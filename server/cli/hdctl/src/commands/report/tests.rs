use serde_json::{Value, json};
use server_common::api::{MorningReport, WeeklyReport};
use wiremock::matchers::{method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{render_morning, render_weekly};
use crate::args::ReportChoice;
use crate::testkit::{context, output};

fn morning_json() -> Value {
    json!({
        "at": "2026-12-21T06:00:00Z",
        "verdict": "look",
        "reasons": [{ "code": "disk_low", "subject": "/data", "value": 7.5 }],
        "services": [
            { "service": "collector", "last_heartbeat": "2026-12-21T05:59:30Z", "state": "up" },
            { "service": "bot", "last_heartbeat": null, "state": "down" }
        ],
        "volumes": [{
            "volume": "/data", "roles": ["archive"], "total_bytes": 107374182400_u64,
            "free_bytes": 8053063680_u64, "free_percent": 7.5
        }],
        "backup": { "last_at": null, "last_bytes": 2048, "last_result": "ok", "kept": 3 },
        "restore_check": { "last_at": null, "ok": null },
        "failures": {
            "failed_jobs": 1,
            "alerts": [{ "name": "service_down", "count": 2 }],
            "processes": [{ "name": "tools.call", "count": 4 }]
        },
        "queues": [{ "stream": "MSG", "consumer": "indexer", "pending": 5, "ack_pending": 0, "redelivered": 0 }],
        "collected": { "messages": 12, "chats": 2 },
        "models_known": true,
        "models": [{
            "provider": "p", "model_group": "smart-cloud", "requests": 3,
            "prompt_tokens": 100, "completion_tokens": 50, "failures": 1
        }],
        "next_jobs": [{ "name": "backup", "at": "2026-12-22T01:00:00Z" }]
    })
}

fn empty_morning_json() -> Value {
    json!({
        "at": "2026-12-21T06:00:00Z", "verdict": "fine", "reasons": [], "services": [],
        "volumes": [], "backup": { "last_at": null, "last_bytes": null, "last_result": null, "kept": 0 },
        "restore_check": { "last_at": null, "ok": null },
        "failures": { "failed_jobs": 0, "alerts": [], "processes": [] },
        "queues": [], "collected": { "messages": 0, "chats": 0 },
        "models_known": true, "models": [], "next_jobs": []
    })
}

fn weekly_json() -> Value {
    json!({
        "at": "2026-12-21T06:00:00Z", "week_from": "2026-12-14T06:00:00Z",
        "week_to": "2026-12-21T06:00:00Z", "history_days": 3, "enough_history": false,
        "slowest": [{ "process": "tools.call", "label": "", "runs": 40, "p50_ms": 120, "p95_ms": 900,
                      "previous_p95_ms": null, "ratio": null }],
        "slower": [{ "process": "llm.chat", "label": "", "runs": 9, "p50_ms": 300, "p95_ms": 2000,
                     "previous_p95_ms": 1000, "ratio": 2.0 }],
        "failures": [{ "process": "tools.call", "error": "timeout", "count": 4, "runs": 40, "percent": 10.0 }],
        "new_failures": [],
        "tools": { "most": [{ "name": "search_messages", "count": 12 }], "never": ["a", "b"], "idle": ["old"] },
        "commands": { "most": [], "never": [], "idle": [] },
        "presets": { "most": [], "never": [], "idle": [] },
        "models": [{ "alias": "smart", "calls": 10, "failed": 2, "fallbacks": 1, "tokens_in": 200,
                     "tokens_out": 100, "p50_ms": 1, "p95_ms": 2, "previous_tokens": null }],
        "spending": [{ "alias": "smart", "tokens": 900, "days_warned": 1, "days_at_limit": 0,
                       "refused": 0, "degraded": 0, "exhausted": 0 }],
        "growth": [{ "subject": "messages", "current": 500, "previous": 444, "change_percent": 12.5 }],
        "disk_forecasts": [
            { "volume": "/data", "free_bytes": 1073741824_u64, "lost_per_day": 100, "days_left": 12 },
            { "volume": "/backups", "free_bytes": 2048, "lost_per_day": 0, "days_left": null }
        ],
        "observations": [{ "code": "disk_filling", "subject": "/data", "value": 12.0 }]
    })
}

fn empty_weekly_json() -> Value {
    json!({
        "at": "2026-12-21T06:00:00Z", "week_from": "2026-12-14T06:00:00Z",
        "week_to": "2026-12-21T06:00:00Z", "history_days": 12, "enough_history": true,
        "slowest": [], "slower": [], "failures": [], "new_failures": [],
        "tools": { "most": [], "never": [], "idle": [] },
        "commands": { "most": [], "never": [], "idle": [] },
        "presets": { "most": [], "never": [], "idle": [] },
        "models": [], "growth": [], "disk_forecasts": [], "observations": []
    })
}

fn morning(value: Value) -> MorningReport {
    serde_json::from_value(value).expect("a morning report")
}

fn weekly(value: Value) -> WeeklyReport {
    serde_json::from_value(value).expect("a weekly report")
}

#[test]
fn the_morning_report_names_the_verdict_the_reasons_and_every_section() {
    let text = render_morning(&morning(morning_json()));
    for needle in [
        "Morning report, ",
        "Verdict: look at this",
        "  - disk_low /data (7.5)",
        "collector: up",
        "bot: down",
        "/data: 7.5 GiB free of 100.0 GiB (7.5%)",
        "last - 2.0 KiB ok, kept 3",
        "restore check - never run",
        "failed jobs: 1",
        "alert service_down: 2",
        "process tools.call: 4",
        "MSG/indexer: 5 pending",
        "12 messages, 2 chats",
        "smart-cloud: 3 requests, 150 tokens, 1 failures",
        "backup at ",
    ] {
        assert!(text.contains(needle), "{needle}\n{text}");
    }
    assert!(!text.ends_with('\n'));
}

#[test]
fn an_empty_morning_report_says_fine_and_leaves_out_the_sections_with_nothing() {
    let text = render_morning(&morning(empty_morning_json()));
    assert!(text.contains("Verdict: fine"), "{text}");
    for title in [
        "Services",
        "Volumes",
        "Queues",
        "Models, 24 h",
        "Spending today",
        "Next jobs",
    ] {
        assert!(!text.contains(title), "{title}\n{text}");
    }
    assert!(text.contains("failed jobs: 0"));
    assert!(text.contains("0 messages, 0 chats"));
}

#[test]
fn an_unreadable_spend_log_is_said_not_shown_as_no_models() {
    let mut value = empty_morning_json();
    value["models_known"] = json!(false);
    let text = render_morning(&morning(value));
    assert!(text.contains("the spend log could not be read"), "{text}");
}

#[test]
fn a_failed_restore_check_is_said_as_failed() {
    let mut value = empty_morning_json();
    value["restore_check"] = json!({ "last_at": "2026-12-01T03:00:00Z", "ok": false });
    let text = render_morning(&morning(value));
    assert!(text.contains("restore check "), "{text}");
    assert!(text.contains(" failed"), "{text}");
}

#[test]
fn the_weekly_report_prints_what_it_found_and_warns_of_a_short_history() {
    let text = render_weekly(&weekly(weekly_json()));
    for needle in [
        "Weekly report, ",
        "(3 days of history, too little to compare)",
        "disk_filling /data (12)",
        "tools.call: 40 runs, p50 120 ms, p95 900 ms",
        "llm.chat: 9 runs, p50 300 ms, p95 2000 ms",
        "tools.call timeout: 4 of 40 (10.0%)",
        "search_messages: 12",
        "never used: a, b",
        "silent this week: old",
        "smart: 10 calls, 2 failed, 1 fallbacks, 300 tokens",
        "smart: 900 tokens",
        "messages: 500 (+12.5%)",
        "/data: 1.0 GiB free, full in about 12 days",
        "/backups: 2.0 KiB free, not shrinking",
    ] {
        assert!(text.contains(needle), "{needle}\n{text}");
    }
    assert!(!text.contains("New failures"), "{text}");
}

#[test]
fn an_empty_weekly_report_is_one_line_with_nothing_to_compare_against_missing() {
    let text = render_weekly(&weekly(empty_weekly_json()));
    assert!(text.contains("(12 days of history)"), "{text}");
    assert!(!text.contains("too little"), "{text}");
    assert_eq!(text.lines().count(), 1, "{text}");
}

async fn serve(kind: &str, body: Value) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(format!("/v1/reports/{kind}")))
        .and(query_param_is_missing("fresh"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn the_morning_command_reads_the_kept_report_and_prints_it() {
    let server = serve("morning", morning_json()).await;
    let context = context(&server.uri(), &server.uri(), false);
    super::run(&context, ReportChoice::Morning, false)
        .await
        .expect("ok");
    assert!(output(&context).contains("Verdict: look at this"));
}

#[tokio::test]
async fn fresh_asks_for_a_new_report() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/reports/weekly"))
        .and(query_param("fresh", "true"))
        .respond_with(ResponseTemplate::new(200).set_body_json(weekly_json()))
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::run(&context, ReportChoice::Weekly, true)
        .await
        .expect("ok");
    assert!(output(&context).contains("Weekly report, "));
}

#[tokio::test]
async fn with_json_both_reports_are_printed_as_they_came() {
    for (kind, choice, body, field, expected) in [
        (
            "morning",
            ReportChoice::Morning,
            morning_json(),
            "verdict",
            "look",
        ),
        (
            "weekly",
            ReportChoice::Weekly,
            weekly_json(),
            "enough_history",
            "false",
        ),
    ] {
        let server = serve(kind, body).await;
        let context = context(&server.uri(), &server.uri(), true);
        super::run(&context, choice, false).await.expect("ok");
        let printed: Value = serde_json::from_str(&output(&context)).expect("json");
        assert_eq!(
            printed[field].to_string().trim_matches('"'),
            expected,
            "{kind}"
        );
        assert!(!output(&context).contains("Verdict:"));
    }
}

#[tokio::test]
async fn a_server_error_is_an_error_and_prints_nothing() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/reports/morning"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    let result = super::run(&context, ReportChoice::Morning, false).await;
    assert!(result.is_err());
    assert_eq!(output(&context), "");
}
