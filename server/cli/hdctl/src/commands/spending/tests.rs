use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::testkit::{context, output};

fn report() -> serde_json::Value {
    json!({
        "at": "2026-12-21T12:00:00Z", "day": "2026-12-21", "zone": "UTC", "warn_percent": 80,
        "aliases": [{
            "alias": "smart", "paid": true, "limit": 1000, "tokens_in": 700, "tokens_out": 150,
            "calls": 9, "estimated_calls": 2, "estimated_tokens": 40, "percent": 85.0,
            "status": "warning", "refused": 3,
            "models": [{ "model": "gemini-test", "calls": 9, "tokens": 850 }, { "model": "", "calls": 1, "tokens": 5 }]
        }, {
            "alias": "small", "paid": false, "limit": null, "tokens_in": 10, "tokens_out": 5,
            "calls": 1, "estimated_calls": 0, "estimated_tokens": 0, "percent": null,
            "status": "free", "refused": 0, "models": []
        }],
        "chains": [{ "alias": "smart", "state": "exhausted", "clean": 4, "degraded": 1, "exhausted": 2 }]
    })
}

#[tokio::test]
async fn spending_reads_the_route_and_prints_each_alias_against_its_limit() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/spending"))
        .respond_with(ResponseTemplate::new(200).set_body_json(report()))
        .expect(1)
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), false);
    super::run(&context).await.expect("ok");
    let text = output(&context);
    for needle in [
        "2026-12-21 (UTC)",
        "smart: 850 tokens of 1000 (85.0%) - WARNING",
        "9 calls (700 in, 150 out), 3 refused",
        "2 replies carried no usage and were estimated (40 tokens)",
        "gemini-test: 9 calls, 850 tokens",
        "(unnamed)",
        "small: 15 tokens - free, not limited",
        "smart: no model of the chain answered (4 clean, 1 degraded, 2 exhausted)",
    ] {
        assert!(text.contains(needle), "{needle}\n{text}");
    }
}

#[tokio::test]
async fn with_json_the_answer_is_printed_as_it_came() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/spending"))
        .respond_with(ResponseTemplate::new(200).set_body_json(report()))
        .mount(&server)
        .await;
    let context = context(&server.uri(), &server.uri(), true);
    super::run(&context).await.expect("ok");
    let printed: serde_json::Value = serde_json::from_str(&output(&context)).expect("json");
    assert_eq!(printed["aliases"][0]["status"], "warning");
}

#[test]
fn a_quiet_day_says_so() {
    let quiet = json!({
        "at": "2026-12-21T12:00:00Z", "day": "2026-12-21", "zone": "UTC", "warn_percent": 80,
        "aliases": [], "chains": []
    });
    let report = serde_json::from_value(quiet).expect("a report");
    assert!(super::render(&report).contains("No model was called today."));
}

#[test]
fn the_reports_get_one_short_line_per_alias_and_only_the_chains_in_trouble() {
    let report = serde_json::from_value(report()).expect("a report");
    let lines = server_common::report_render::summary_lines(&report);
    assert_eq!(
        lines,
        [
            "smart: 850 of 1000 tokens - WARNING",
            "small: 15 tokens - free, not limited",
            "chain smart: no model of the chain answered",
        ]
    );
}

#[test]
fn a_week_line_names_the_days_at_and_near_the_limit() {
    let week = server_common::api::SpendingWeek {
        alias: "smart".into(),
        tokens: 5000,
        days_warned: 1,
        days_at_limit: 2,
        refused: 4,
        degraded: 5,
        exhausted: 1,
    };
    assert_eq!(
        server_common::report_render::week_lines(&[week]),
        [
            "smart: 5000 tokens, 2 days at the limit, 1 days near it, 4 refused, 5 degraded, 1 exhausted"
        ]
    );
}
