use axum::http::StatusCode;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use server_common::config::{ServerConfig, SpendingConfig};

use super::harness::{Harness, Options};
use crate::spending::watch;

fn today() -> String {
    Timestamp::now().to_zoned(TimeZone::UTC).date().to_string()
}

async fn harness(limit: u64) -> Harness {
    let config = ServerConfig {
        spending: SpendingConfig {
            paid_aliases: vec!["smart".into()],
            daily_tokens: limit,
            ..SpendingConfig::default()
        },
        ..ServerConfig::default()
    };
    Harness::start_with(Options {
        config,
        ..Options::default()
    })
    .await
}

async fn add(harness: &Harness, alias: &str, model: &str, tokens_in: i64, tokens_out: i64) {
    sqlx::query(
        "INSERT INTO model_spending (day, alias, model, calls, tokens_in, tokens_out)
         VALUES ($1::text::date, $2, $3, 1, $4, $5)
         ON CONFLICT (day, alias, model) DO UPDATE SET
             tokens_in = model_spending.tokens_in + EXCLUDED.tokens_in,
             tokens_out = model_spending.tokens_out + EXCLUDED.tokens_out",
    )
    .bind(today())
    .bind(alias)
    .bind(model)
    .bind(tokens_in)
    .bind(tokens_out)
    .execute(harness.pool())
    .await
    .expect("a usage row");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn spending_shows_today_against_the_limit_and_nothing_else() {
    let harness = harness(1000).await;
    add(&harness, "smart", "gemini", 500, 350).await;
    add(&harness, "small", "gemini-lite", 40, 10).await;
    sqlx::query(
        "INSERT INTO model_spending (day, alias, model, tokens_in) VALUES
         ((now() at time zone 'utc')::date - 1, 'smart', 'gemini', 99999)",
    )
    .execute(harness.pool())
    .await
    .expect("yesterday");
    let (status, report) = harness.get("/v1/spending").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["day"], today());
    let aliases = report["aliases"].as_array().expect("aliases");
    let smart = aliases
        .iter()
        .find(|a| a["alias"] == "smart")
        .expect("smart");
    assert_eq!(smart["limit"], 1000);
    assert_eq!(smart["status"], "warning");
    assert_eq!(smart["tokens_in"], 500);
    let small = aliases
        .iter()
        .find(|a| a["alias"] == "small")
        .expect("small");
    assert_eq!(small["status"], "free");
    assert!(small["limit"].is_null());
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_warning_and_the_limit_are_each_told_once_a_day() {
    let harness = harness(1000).await;
    add(&harness, "smart", "gemini", 400, 400).await;
    watch::check(&harness.state).await;
    watch::check(&harness.state).await;
    assert_eq!(harness.count_events("ALERT", "evt.alert.warning").await, 1);
    let warning = harness
        .last_event("ALERT", "evt.alert.warning")
        .await
        .expect("an alert");
    assert_eq!(warning["payload"]["code"], "spending_warn");
    assert_eq!(warning["payload"]["details"]["subject"], "smart");

    add(&harness, "smart", "gemini", 300, 0).await;
    watch::check(&harness.state).await;
    watch::check(&harness.state).await;
    assert_eq!(harness.count_events("ALERT", "evt.alert.critical").await, 1);
    assert_eq!(harness.count_events("ALERT", "evt.alert.warning").await, 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_restart_does_not_repeat_what_was_told() {
    let harness = harness(1000).await;
    add(&harness, "smart", "gemini", 1000, 0).await;
    watch::check(&harness.state).await;
    let (stored,): (serde_json::Value,) =
        sqlx::query_as("SELECT value FROM settings WHERE key = 'spending.watch.state'")
            .fetch_one(harness.pool())
            .await
            .expect("the memory");
    assert!(stored["limited"].as_array().expect("limited").len() == 1);
    watch::check(&harness.state).await;
    assert_eq!(harness.count_events("ALERT", "evt.alert.critical").await, 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_exhausted_free_chain_is_told_once_and_its_recovery_in_one_line() {
    let harness = harness(0).await;
    sqlx::query(
        "INSERT INTO model_chain_days (day, alias, exhausted, last_exhausted_at)
         VALUES ($1::text::date, 'smart', 3, now() - interval '5 minutes')",
    )
    .bind(today())
    .execute(harness.pool())
    .await
    .expect("a chain row");
    watch::check(&harness.state).await;
    watch::check(&harness.state).await;
    assert_eq!(harness.count_events("ALERT", "evt.alert.warning").await, 1);
    let told = harness
        .last_event("ALERT", "evt.alert.warning")
        .await
        .expect("an alert");
    assert_eq!(told["payload"]["code"], "models_exhausted");

    sqlx::query(
        "UPDATE model_chain_days SET clean = 2, last_clean_at = now() WHERE alias = 'smart'",
    )
    .execute(harness.pool())
    .await
    .expect("recovered");
    watch::check(&harness.state).await;
    watch::check(&harness.state).await;
    assert_eq!(harness.count_events("ALERT", "evt.alert.info").await, 1);
    let line = harness
        .last_event("ALERT", "evt.alert.info")
        .await
        .expect("an alert");
    assert_eq!(line["payload"]["code"], "models_recovered");
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_morning_report_carries_the_spending_and_names_a_limit_reached() {
    let harness = harness(1000).await;
    add(&harness, "smart", "gemini", 1200, 0).await;
    let (status, report) = harness.get("/v1/reports/morning?fresh=true").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["spending"]["aliases"][0]["status"], "limit_reached");
    let reasons: Vec<&str> = report["reasons"]
        .as_array()
        .expect("reasons")
        .iter()
        .filter_map(|reason| reason["code"].as_str())
        .collect();
    assert!(reasons.contains(&"spending_limit"), "{reasons:?}");
}
