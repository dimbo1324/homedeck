mod support;

use server_common::spending::{ChainOutcome, ChainRecord, SpendingLedger, UsageRecord};
use server_db::spending::PgSpending;

fn usage(day: &str, alias: &str, model: &str, tokens_in: u64, tokens_out: u64) -> UsageRecord {
    UsageRecord {
        day: day.to_string(),
        alias: alias.to_string(),
        model: model.to_string(),
        tokens_in,
        tokens_out,
        estimated: false,
    }
}

fn chain(day: &str, alias: &str, outcome: ChainOutcome) -> ChainRecord {
    ChainRecord {
        day: day.to_string(),
        alias: alias.to_string(),
        outcome,
    }
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_day_s_total_adds_up_over_the_models_that_answered() {
    let db = support::start().await;
    let ledger = PgSpending(db.pool.clone());
    ledger
        .add_usage(&usage("2026-12-21", "smart", "gemini", 10, 5))
        .await
        .unwrap();
    ledger
        .add_usage(&usage("2026-12-21", "smart", "groq", 20, 1))
        .await
        .unwrap();
    ledger
        .add_usage(&usage("2026-12-21", "small", "gemini-lite", 7, 7))
        .await
        .unwrap();
    ledger
        .add_usage(&usage("2026-12-22", "smart", "gemini", 1000, 0))
        .await
        .unwrap();
    assert_eq!(ledger.used_tokens("2026-12-21", "smart").await.unwrap(), 36);
    assert_eq!(ledger.used_tokens("2026-12-21", "small").await.unwrap(), 14);
    assert_eq!(
        ledger.used_tokens("2026-12-22", "smart").await.unwrap(),
        1000
    );
    assert_eq!(ledger.used_tokens("2026-12-23", "smart").await.unwrap(), 0);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn concurrent_adds_are_all_counted_and_survive_a_new_connection() {
    let db = support::start().await;
    let mut tasks = Vec::new();
    for _ in 0..40 {
        let ledger = PgSpending(db.pool.clone());
        tasks.push(tokio::spawn(async move {
            ledger
                .add_usage(&usage("2026-12-21", "smart", "gemini", 3, 2))
                .await
                .unwrap();
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    let ledger = PgSpending(db.pool.clone());
    assert_eq!(
        ledger.used_tokens("2026-12-21", "smart").await.unwrap(),
        200
    );
    let (calls,): (i64,) = sqlx::query_as(
        "SELECT calls FROM model_spending WHERE alias = 'smart' AND model = 'gemini'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(calls, 40);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_estimated_reply_is_counted_and_marked() {
    let db = support::start().await;
    let ledger = PgSpending(db.pool.clone());
    let mut record = usage("2026-12-21", "smart", "gemini", 6, 4);
    record.estimated = true;
    ledger.add_usage(&record).await.unwrap();
    ledger
        .add_usage(&usage("2026-12-21", "smart", "gemini", 1, 1))
        .await
        .unwrap();
    let (calls, estimated_calls, estimated_tokens): (i64, i64, i64) =
        sqlx::query_as("SELECT calls, estimated_calls, estimated_tokens FROM model_spending")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!((calls, estimated_calls, estimated_tokens), (2, 1, 10));
    assert_eq!(ledger.used_tokens("2026-12-21", "smart").await.unwrap(), 12);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_chain_keeps_a_count_and_the_last_instant_of_each_outcome() {
    let db = support::start().await;
    let ledger = PgSpending(db.pool.clone());
    for outcome in [
        ChainOutcome::Clean,
        ChainOutcome::Clean,
        ChainOutcome::Exhausted,
        ChainOutcome::Degraded,
        ChainOutcome::Refused,
    ] {
        ledger
            .note_chain(&chain("2026-12-21", "smart", outcome))
            .await
            .unwrap();
    }
    let (clean, degraded, exhausted, refused, last_clean, last_exhausted): (
        i64,
        i64,
        i64,
        i64,
        Option<jiff_sqlx::Timestamp>,
        Option<jiff_sqlx::Timestamp>,
    ) = sqlx::query_as(
        "SELECT clean, degraded, exhausted, refused, last_clean_at, last_exhausted_at
         FROM model_chain_days WHERE alias = 'smart'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!((clean, degraded, exhausted, refused), (2, 1, 1, 1));
    assert!(last_clean.is_some() && last_exhausted.is_some());
}
