//! The three ranked lists of a hybrid search. Each returns only keys, best first, under the
//! same filters; text and snippets are fetched once, for the page that is shown.

use std::collections::HashSet;

use sqlx::{Acquire, FromRow, PgPool, Postgres, QueryBuilder};

use super::fuse::{Candidate, MsgKey};
use crate::error::{Result, ToolError};
use crate::pg_query::Fragment;

pub(crate) const LIST_LIMIT: i64 = 100;

#[derive(FromRow)]
struct KeyRow {
    chat_id: i64,
    msg_id: i64,
    date: jiff_sqlx::Timestamp,
}

fn candidates(rows: Vec<KeyRow>) -> Vec<Candidate> {
    let mut seen = HashSet::new();
    rows.into_iter()
        .map(|row| Candidate {
            key: MsgKey {
                chat_id: row.chat_id,
                msg_id: row.msg_id,
            },
            date: server_db::from_db(row.date),
        })
        .filter(|candidate| seen.insert(candidate.key))
        .collect()
}

pub(crate) enum Order<'a> {
    /// By `ts_rank_cd` against this websearch query.
    Rank(&'a str),
    Newest,
    Oldest,
}

pub(crate) async fn keyword(
    pool: &PgPool,
    filter: &Fragment,
    order: Order<'_>,
    limit: i64,
) -> Result<Vec<Candidate>> {
    let mut builder: QueryBuilder<Postgres> =
        QueryBuilder::new("SELECT m.chat_id, m.msg_id, m.date FROM messages m WHERE ");
    filter.push_into(&mut builder);
    match order {
        Order::Rank(query) => {
            builder.push(" ORDER BY ts_rank_cd(m.tsv, hd_query(");
            builder.push_bind(query.to_string());
            builder.push(")) DESC, m.date DESC, m.msg_id DESC");
        }
        Order::Newest => {
            builder.push(" ORDER BY m.date DESC, m.msg_id DESC");
        }
        Order::Oldest => {
            builder.push(" ORDER BY m.date ASC, m.msg_id ASC");
        }
    }
    builder.push(" LIMIT ");
    builder.push_bind(limit);
    let rows: Vec<KeyRow> = builder.build_query_as().fetch_all(pool).await?;
    Ok(candidates(rows))
}

/// Words that are almost the query's: a typo, an ending, a transliteration. `<%` is trigram
/// word similarity, which a GIN trigram index answers.
pub(crate) async fn trigram(
    pool: &PgPool,
    filter: &Fragment,
    text: &str,
) -> Result<Vec<Candidate>> {
    let mut builder: QueryBuilder<Postgres> =
        QueryBuilder::new("SELECT m.chat_id, m.msg_id, m.date FROM messages m WHERE ");
    filter.push_into(&mut builder);
    builder.push(" AND ");
    builder.push_bind(text.to_string());
    builder.push(" <% m.text ORDER BY word_similarity(");
    builder.push_bind(text.to_string());
    builder.push(", m.text) DESC, m.date DESC LIMIT ");
    builder.push_bind(LIST_LIMIT);
    let rows: Vec<KeyRow> = builder.build_query_as().fetch_all(pool).await?;
    Ok(candidates(rows))
}

/// The nearest vectors under the filters. HNSW answers an unfiltered question exactly, but a
/// filtered one only finds what its first candidates satisfy, so the transaction asks
/// pgvector to keep scanning until enough rows pass (an extension setting that older versions
/// lack, which is then skipped).
pub(crate) async fn vector(
    pool: &PgPool,
    filter: &Fragment,
    query_vector: &[f32],
) -> Result<Vec<Candidate>> {
    let half = server_db::vector::to_half(query_vector)
        .map_err(|error| ToolError::unavailable(error.to_string()))?;
    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
        "SELECT e.chat_id, e.msg_id, e.date FROM embeddings e \
         JOIN messages m ON m.chat_id = e.chat_id AND m.msg_id = e.msg_id AND m.date = e.date \
         WHERE ",
    );
    filter.push_into(&mut builder);
    builder.push(" ORDER BY e.vec <=> ");
    builder.push_bind(half);
    builder.push(" LIMIT ");
    builder.push_bind(LIST_LIMIT);

    let mut transaction = pool.begin().await?;
    tune_hnsw(&mut transaction).await;
    let rows: Vec<KeyRow> = builder
        .build_query_as()
        .fetch_all(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(candidates(rows))
}

async fn tune_hnsw(transaction: &mut sqlx::Transaction<'_, Postgres>) {
    let mut savepoint = match (&mut *transaction).begin().await {
        Ok(savepoint) => savepoint,
        Err(error) => {
            tracing::debug!(%error, "no savepoint for the HNSW settings");
            return;
        }
    };
    let applied = sqlx::query(
        "SELECT set_config('hnsw.ef_search', '100', true), \
                set_config('hnsw.iterative_scan', 'relaxed_order', true), \
                set_config('hnsw.max_scan_tuples', '40000', true)",
    )
    .execute(&mut *savepoint)
    .await;
    match applied {
        Ok(_) => {
            if let Err(error) = savepoint.commit().await {
                tracing::debug!(%error, "HNSW settings not kept");
            }
        }
        Err(error) => {
            tracing::debug!(%error, "this pgvector has no iterative scan");
            if let Err(error) = savepoint.rollback().await {
                tracing::debug!(%error, "savepoint not rolled back");
            }
        }
    }
}
