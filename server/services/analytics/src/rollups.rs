//! `job.rollups`: day → week → month roll-ups of the top-K terms, and `chat_daily` lines for
//! days the streaming counters missed (the service was down). Only terms already in
//! `term_daily` (the day's top-K) are rolled up, and only the K most frequent per chat
//! survive in a roll-up: the vocabulary never grows a table.

use jiff::Timestamp;
use jiff::civil::Date;
use server_common::logging::{note, skipped};
use server_db::settings;
use sqlx::PgPool;

use crate::calendar;
use crate::error::Result;
use crate::sketch::topk;

const SETTING_LAST_RUN: &str = "analytics.rollups.last_run_at";
const DEFAULT_LOOKBACK_DAYS: i64 = 35;

pub async fn run(pool: &PgPool, from: Option<Timestamp>, to: Option<Timestamp>) -> Result<()> {
    let now = Timestamp::now();
    let to = to.unwrap_or(now);
    let from = match from {
        Some(from) => from,
        None => settings::get::<Timestamp>(pool, SETTING_LAST_RUN)
            .await?
            .unwrap_or(calendar::day_start(calendar::add_days(
                calendar::utc_day(to),
                -DEFAULT_LOOKBACK_DAYS,
            )?)?),
    };
    if from >= to {
        skipped();
        return Ok(());
    }
    let (first_day, last_day) = (calendar::utc_day(from), calendar::utc_day(to));

    let refreshed = refresh_chat_daily(pool, first_day, last_day, now).await?;

    let mut weeks = 0usize;
    let mut week = calendar::week_start(first_day)?;
    while week <= last_day {
        roll_up(pool, "week", week, calendar::add_days(week, 7)?).await?;
        weeks += 1;
        week = calendar::add_days(week, 7)?;
    }
    let mut months = 0usize;
    let mut month = first_day.first_of_month();
    while month <= last_day {
        let next = calendar::next_month(month)?;
        roll_up(pool, "month", month, next).await?;
        months += 1;
        month = next;
    }

    settings::set(pool, SETTING_LAST_RUN, &to).await?;
    note("weeks", weeks);
    note("months", months);
    note("refreshed_chat_days", refreshed);
    Ok(())
}

/// Fills `chat_daily` for finished days that have no line, from the messages themselves.
/// Today is left to the streaming counters: a line written here would be counted twice.
async fn refresh_chat_daily(
    pool: &PgPool,
    first_day: Date,
    last_day: Date,
    now: Timestamp,
) -> Result<u64> {
    let today = calendar::utc_day(now);
    let end_day = last_day.min(calendar::add_days(today, -1)?);
    if end_day < first_day {
        return Ok(0);
    }
    let from = calendar::day_start(first_day)?;
    let until = calendar::day_start(calendar::add_days(end_day, 1)?)?;
    let done = sqlx::query(
        "INSERT INTO chat_daily (day, chat_id, messages, authors, replies, views, forwards, reactions)
         SELECT (m.date AT TIME ZONE 'UTC')::date, m.chat_id,
                count(*)::int4,
                count(DISTINCT m.sender_id)::int4,
                (count(*) FILTER (WHERE m.reply_to IS NOT NULL))::int4,
                COALESCE(sum(m.views), 0)::int8,
                COALESCE(sum(m.forwards), 0)::int8,
                COALESCE(sum(m.reactions_total), 0)::int8
         FROM messages m
         WHERE m.date >= $1 AND m.date < $2 AND m.deleted_at IS NULL AND m.service IS NULL
         GROUP BY 1, 2
         ON CONFLICT (day, chat_id) DO NOTHING",
    )
    .bind(server_db::to_db(from))
    .bind(server_db::to_db(until))
    .execute(pool)
    .await?;
    Ok(done.rows_affected())
}

async fn roll_up(pool: &PgPool, grain: &str, start: Date, end: Date) -> Result<()> {
    let (start_text, end_text) = (start.to_string(), end.to_string());
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM term_rollups WHERE grain = $1 AND period = $2::date")
        .bind(grain)
        .bind(&start_text)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO term_rollups (grain, period, chat_id, term, count)
         SELECT $1::text, $2::date, ranked.chat_id, ranked.term, ranked.total
         FROM (
            SELECT chat_id, term, sum(count)::int4 AS total,
                   row_number() OVER (PARTITION BY chat_id ORDER BY sum(count) DESC, term) AS rank
            FROM term_daily
            WHERE day >= $2::date AND day < $3::date
            GROUP BY chat_id, term
         ) ranked
         WHERE ranked.rank <= $4",
    )
    .bind(grain)
    .bind(&start_text)
    .bind(&end_text)
    .bind(topk::CAPACITY as i64)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}
