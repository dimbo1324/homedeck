//! The spending guard's ledger (`model_spending`, `model_chain_days`, Q73 item 9): the one
//! place every service counts a model reply into, so the day's total is shared and survives
//! a restart. The Python side writes the same rows with the same statements
//! (`homedeck_common/spending.py`).

use async_trait::async_trait;
use server_common::CommonError;
use server_common::spending::{ChainOutcome, ChainRecord, SpendingLedger, UsageRecord};
use sqlx::PgPool;

use crate::DbError;

#[derive(Clone)]
pub struct PgSpending(pub PgPool);

fn clamp(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}

fn failed(error: sqlx::Error) -> CommonError {
    CommonError::from(DbError::from(error))
}

#[async_trait]
impl SpendingLedger for PgSpending {
    async fn used_tokens(&self, day: &str, alias: &str) -> server_common::Result<u64> {
        let (used,): (i64,) = sqlx::query_as(
            "SELECT COALESCE(sum(tokens_in + tokens_out), 0)::bigint FROM model_spending
             WHERE day = $1::text::date AND alias = $2",
        )
        .bind(day)
        .bind(alias)
        .fetch_one(&self.0)
        .await
        .map_err(failed)?;
        Ok(u64::try_from(used).unwrap_or(0))
    }

    async fn add_usage(&self, record: &UsageRecord) -> server_common::Result<()> {
        let tokens = clamp(record.tokens_in.saturating_add(record.tokens_out));
        sqlx::query(
            "INSERT INTO model_spending
                 (day, alias, model, calls, tokens_in, tokens_out, estimated_calls, estimated_tokens)
             VALUES ($1::text::date, $2, $3, 1, $4, $5, $6, $7)
             ON CONFLICT (day, alias, model) DO UPDATE SET
                 calls = model_spending.calls + 1,
                 tokens_in = model_spending.tokens_in + EXCLUDED.tokens_in,
                 tokens_out = model_spending.tokens_out + EXCLUDED.tokens_out,
                 estimated_calls = model_spending.estimated_calls + EXCLUDED.estimated_calls,
                 estimated_tokens = model_spending.estimated_tokens + EXCLUDED.estimated_tokens,
                 updated_at = now()",
        )
        .bind(&record.day)
        .bind(&record.alias)
        .bind(&record.model)
        .bind(clamp(record.tokens_in))
        .bind(clamp(record.tokens_out))
        .bind(i64::from(record.estimated))
        .bind(if record.estimated { tokens } else { 0 })
        .execute(&self.0)
        .await
        .map_err(failed)?;
        Ok(())
    }

    async fn note_chain(&self, record: &ChainRecord) -> server_common::Result<()> {
        let one = |wanted: ChainOutcome| i64::from(record.outcome == wanted);
        sqlx::query(
            "INSERT INTO model_chain_days
                 (day, alias, refused, degraded, exhausted, clean,
                  last_refused_at, last_degraded_at, last_exhausted_at, last_clean_at)
             VALUES ($1::text::date, $2, $3::bigint, $4::bigint, $5::bigint, $6::bigint,
                  CASE WHEN $3::bigint > 0 THEN now() END, CASE WHEN $4::bigint > 0 THEN now() END,
                  CASE WHEN $5::bigint > 0 THEN now() END, CASE WHEN $6::bigint > 0 THEN now() END)
             ON CONFLICT (day, alias) DO UPDATE SET
                 refused = model_chain_days.refused + EXCLUDED.refused,
                 degraded = model_chain_days.degraded + EXCLUDED.degraded,
                 exhausted = model_chain_days.exhausted + EXCLUDED.exhausted,
                 clean = model_chain_days.clean + EXCLUDED.clean,
                 last_refused_at = COALESCE(EXCLUDED.last_refused_at, model_chain_days.last_refused_at),
                 last_degraded_at = COALESCE(EXCLUDED.last_degraded_at, model_chain_days.last_degraded_at),
                 last_exhausted_at = COALESCE(EXCLUDED.last_exhausted_at, model_chain_days.last_exhausted_at),
                 last_clean_at = COALESCE(EXCLUDED.last_clean_at, model_chain_days.last_clean_at)",
        )
        .bind(&record.day)
        .bind(&record.alias)
        .bind(one(ChainOutcome::Refused))
        .bind(one(ChainOutcome::Degraded))
        .bind(one(ChainOutcome::Exhausted))
        .bind(one(ChainOutcome::Clean))
        .execute(&self.0)
        .await
        .map_err(failed)?;
        Ok(())
    }
}
