//! Ratings of answers (`answer_ratings`, Q73 item 10): the owner's thumb up or down under an
//! answer. One rating per answer; the same button again withdraws it. The line it logs carries
//! the answer's id, how it was rated and how the answer came about (alias, cache) — never the
//! question or the answer.

use server_common::api::{RateAction, RateResponse, Rating};
use server_common::logging::{note, observe};
use server_common::process;
use sqlx::PgPool;

use crate::error::AgentError;

#[derive(Clone)]
pub(super) struct Ratings {
    pool: PgPool,
}

impl Ratings {
    pub(super) fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub(super) async fn rate(
        &self,
        answer_id: i64,
        action: RateAction,
    ) -> Result<RateResponse, AgentError> {
        observe(
            process!("agent.rate", answer_id),
            self.apply(answer_id, action),
        )
        .await
    }

    async fn apply(&self, answer_id: i64, action: RateAction) -> Result<RateResponse, AgentError> {
        let mut tx = self.pool.begin().await?;
        let answer: Option<(Option<String>, bool)> = sqlx::query_as(
            "SELECT alias, cached FROM agent_turns
             WHERE id = $1 AND role = 'assistant' FOR UPDATE",
        )
        .bind(answer_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((alias, cached)) = answer else {
            return Err(AgentError::NotFound("there is no such answer".to_string()));
        };
        let current: Option<(i16,)> =
            sqlx::query_as("SELECT rating FROM answer_ratings WHERE answer_id = $1")
                .bind(answer_id)
                .fetch_optional(&mut *tx)
                .await?;
        let current = current.and_then(|(stored,)| Rating::from_stored(stored));
        let next = action.apply(current);
        match next {
            Some(rating) => {
                sqlx::query(
                    "INSERT INTO answer_ratings (answer_id, rating) VALUES ($1, $2)
                     ON CONFLICT (answer_id) DO UPDATE SET rating = EXCLUDED.rating, rated_at = now()",
                )
                .bind(answer_id)
                .bind(rating.stored())
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query("DELETE FROM answer_ratings WHERE answer_id = $1")
                    .bind(answer_id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        tx.commit().await?;
        note("rating", next.map_or("none", Rating::as_str));
        note("previous", current.map_or("none", Rating::as_str));
        note("alias", alias.as_deref().unwrap_or("none"));
        note("cached", cached);
        Ok(RateResponse {
            answer_id,
            rating: next,
        })
    }
}

#[cfg(test)]
mod tests;
