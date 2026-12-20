mod support;

use analytics_service::rollups;
use jiff::{SignedDuration, Timestamp};
use server_db::settings;
use sqlx::PgPool;
use support::{NewMessage, add_chat, add_message, at, count, database};

async fn term(pool: &PgPool, day: &str, chat: i64, term: &str, n: i32) {
    sqlx::query("INSERT INTO term_daily (day, chat_id, term, count) VALUES ($1::date, $2, $3, $4)")
        .bind(day)
        .bind(chat)
        .bind(term)
        .bind(n)
        .execute(pool)
        .await
        .unwrap();
}

async fn rolled(pool: &PgPool, grain: &str, period: &str, term: &str) -> Option<i32> {
    sqlx::query_scalar(
        "SELECT count FROM term_rollups WHERE grain = $1 AND period = $2::date AND term = $3",
    )
    .bind(grain)
    .bind(period)
    .bind(term)
    .fetch_optional(pool)
    .await
    .unwrap()
}

async fn daily(pool: &PgPool, day: &str) -> Option<(i32, i32, i64)> {
    sqlx::query_as("SELECT messages, authors, views FROM chat_daily WHERE day = $1::date")
        .bind(day)
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn days_fall_into_iso_weeks_and_calendar_months() {
    let db = database().await;
    for (day, n) in [
        ("2026-11-30", 1),
        ("2026-12-06", 2),
        ("2026-12-07", 4),
        ("2026-12-13", 8),
        ("2026-12-14", 16),
    ] {
        term(&db.pool, day, 1, "банк", n).await;
    }
    rollups::run(
        &db.pool,
        Some(at("2026-11-30T00:00:00Z")),
        Some(at("2026-12-20T00:00:00Z")),
    )
    .await
    .unwrap();

    assert_eq!(
        rolled(&db.pool, "week", "2026-11-30", "банк").await,
        Some(3)
    );
    assert_eq!(
        rolled(&db.pool, "week", "2026-12-07", "банк").await,
        Some(12)
    );
    assert_eq!(
        rolled(&db.pool, "week", "2026-12-14", "банк").await,
        Some(16)
    );
    assert_eq!(
        rolled(&db.pool, "month", "2026-12-01", "банк").await,
        Some(30)
    );
    assert_eq!(
        rolled(&db.pool, "month", "2026-11-01", "банк").await,
        Some(1)
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_run_is_idempotent_and_replaces_a_stale_total() {
    let db = database().await;
    term(&db.pool, "2026-12-07", 1, "банк", 4).await;
    let (from, to) = (
        Some(at("2026-12-01T00:00:00Z")),
        Some(at("2026-12-20T00:00:00Z")),
    );
    rollups::run(&db.pool, from, to).await.unwrap();
    rollups::run(&db.pool, from, to).await.unwrap();
    assert_eq!(
        rolled(&db.pool, "week", "2026-12-07", "банк").await,
        Some(4)
    );
    term(&db.pool, "2026-12-08", 1, "банк", 6).await;
    rollups::run(&db.pool, from, to).await.unwrap();
    assert_eq!(
        rolled(&db.pool, "week", "2026-12-07", "банк").await,
        Some(10)
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn only_the_thousand_most_frequent_terms_of_a_chat_survive_a_rollup() {
    let db = database().await;
    sqlx::query("INSERT INTO term_daily (day, chat_id, term, count) SELECT '2026-12-07', 1, 'term' || n, 2000 - n FROM generate_series(1, 1005) n")
        .execute(&db.pool)
        .await
        .unwrap();
    term(&db.pool, "2026-12-07", 2, "соседний", 1).await;
    rollups::run(
        &db.pool,
        Some(at("2026-12-07T00:00:00Z")),
        Some(at("2026-12-09T00:00:00Z")),
    )
    .await
    .unwrap();
    assert_eq!(
        count(
            &db.pool,
            "SELECT count(*) FROM term_rollups WHERE grain = 'week' AND chat_id = 1"
        )
        .await,
        1000
    );
    assert_eq!(
        rolled(&db.pool, "week", "2026-12-07", "term1").await,
        Some(1999)
    );
    assert_eq!(
        rolled(&db.pool, "week", "2026-12-07", "term1000").await,
        Some(1000)
    );
    assert_eq!(
        rolled(&db.pool, "week", "2026-12-07", "term1001").await,
        None
    );
    assert_eq!(
        count(
            &db.pool,
            "SELECT count(*) FROM term_rollups WHERE chat_id = 2 AND grain = 'week'"
        )
        .await,
        1
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn missing_days_are_rebuilt_from_messages_but_today_and_existing_lines_are_left_alone() {
    let db = database().await;
    add_chat(&db.pool, 1, None, false).await;
    let now = Timestamp::now();
    let day = |back: i64| (now - SignedDuration::from_hours(24 * back)).to_string();
    let (yesterday, before, today) = (day(1), day(2), now.to_string());
    for (msg, when, sender) in [
        (1, &before, 1),
        (2, &before, 2),
        (3, &yesterday, 1),
        (4, &today, 1),
    ] {
        add_message(
            &db.pool,
            &NewMessage::new(1, msg, when)
                .text("текст сообщения")
                .sender(sender)
                .views(10),
        )
        .await;
    }
    add_message(&db.pool, &NewMessage::new(1, 5, &before).service()).await;
    add_message(
        &db.pool,
        &NewMessage::new(1, 6, &before).text("удалённое").sender(3),
    )
    .await;
    sqlx::query("UPDATE messages SET deleted_at = now() WHERE msg_id = 6")
        .execute(&db.pool)
        .await
        .unwrap();
    let yesterday_day = &yesterday[..10];
    sqlx::query("INSERT INTO chat_daily (day, chat_id, messages, authors, replies) VALUES ($1::date, 1, 99, 9, 0)")
        .bind(yesterday_day)
        .execute(&db.pool)
        .await
        .unwrap();

    rollups::run(
        &db.pool,
        Some(now - SignedDuration::from_hours(24 * 3)),
        Some(now),
    )
    .await
    .unwrap();

    assert_eq!(daily(&db.pool, &before[..10]).await, Some((2, 2, 20)));
    assert_eq!(daily(&db.pool, yesterday_day).await.map(|l| l.0), Some(99));
    assert_eq!(daily(&db.pool, &today[..10]).await, None);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_end_of_a_run_is_remembered_and_the_next_default_run_starts_there() {
    let db = database().await;
    term(&db.pool, "2026-12-01", 1, "старое", 5).await;
    term(&db.pool, "2026-12-15", 1, "новое", 7).await;
    let to = at("2026-12-16T12:00:00Z");
    rollups::run(&db.pool, Some(at("2026-12-01T00:00:00Z")), Some(to))
        .await
        .unwrap();
    let stored: Option<Timestamp> = settings::get(&db.pool, "analytics.rollups.last_run_at")
        .await
        .unwrap();
    assert_eq!(stored, Some(to));

    sqlx::query("DELETE FROM term_rollups")
        .execute(&db.pool)
        .await
        .unwrap();
    rollups::run(&db.pool, None, Some(at("2026-12-17T00:00:00Z")))
        .await
        .unwrap();
    assert_eq!(
        rolled(&db.pool, "week", "2026-12-14", "новое").await,
        Some(7)
    );
    assert_eq!(
        rolled(&db.pool, "week", "2026-11-30", "старое").await,
        None,
        "the week before the last run is not rebuilt"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn an_empty_or_reversed_period_changes_nothing() {
    let db = database().await;
    term(&db.pool, "2026-12-07", 1, "банк", 4).await;
    let moment = at("2026-12-10T00:00:00Z");
    rollups::run(&db.pool, Some(moment), Some(moment))
        .await
        .unwrap();
    rollups::run(&db.pool, Some(at("2026-12-12T00:00:00Z")), Some(moment))
        .await
        .unwrap();
    assert_eq!(
        count(&db.pool, "SELECT count(*) FROM term_rollups").await,
        0
    );
    let stored: Option<Timestamp> = settings::get(&db.pool, "analytics.rollups.last_run_at")
        .await
        .unwrap();
    assert_eq!(stored, None);
}
