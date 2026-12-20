use knowledge_core::hot::{Penalties, Weights};
use serde_json::json;
use server_common::config::HotConfig;
use server_db::settings;
use sqlx::PgPool;

use super::model::{Scored, Window, penalties_from, weights_from};
use crate::error::Result;

const KEEP_DAYS: i32 = 3;

/// The fitted weights when feedback produced some, else the ones in `server.toml`.
pub async fn resolve(pool: &PgPool, config: &HotConfig) -> Result<(Weights, Penalties)> {
    let fitted: Option<Weights> = settings::get(pool, settings::keys::HOT_WEIGHTS_FITTED).await?;
    Ok((
        fitted.unwrap_or_else(|| weights_from(&config.weights)),
        penalties_from(&config.penalties),
    ))
}

/// Writes the window's items and drops the rows of the same window an earlier run left
/// behind, in one transaction: a reader never sees the period half-written.
pub async fn replace(pool: &PgPool, window: Window, scored: &[Scored]) -> Result<()> {
    let (from, to) = (server_db::to_db(window.from), server_db::to_db(window.to));
    let mut tx = pool.begin().await?;
    for item in scored {
        let candidate = &item.candidate;
        let members: Vec<[i64; 2]> = candidate
            .members
            .iter()
            .map(|(chat, msg)| [*chat, *msg])
            .collect();
        let features = json!({
            "features": candidate.features,
            "chat_ids": candidate.chat_ids,
            "members": members,
            "label": candidate.label,
            "terms": candidate.terms,
        });
        sqlx::query(
            "INSERT INTO hot_items (period_from, period_to, item_type, item_id, score, features, computed_at)
             VALUES ($1, $2, $3, $4, $5, $6, now())
             ON CONFLICT (period_from, period_to, item_type, item_id) DO UPDATE SET
                score = EXCLUDED.score, features = EXCLUDED.features, computed_at = now()",
        )
        .bind(from)
        .bind(to)
        .bind(candidate.kind.item_type())
        .bind(candidate.kind.item_id())
        .bind(item.score)
        .bind(features)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "DELETE FROM hot_items WHERE period_from = $1 AND period_to = $2 AND computed_at < now()",
    )
    .bind(from)
    .bind(to)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Windows end at the moment a run started, so every run adds its own; old ones go.
pub async fn prune(pool: &PgPool) -> Result<u64> {
    Ok(
        sqlx::query("DELETE FROM hot_items WHERE computed_at < now() - make_interval(days => $1)")
            .bind(KEEP_DAYS)
            .execute(pool)
            .await?
            .rows_affected(),
    )
}
