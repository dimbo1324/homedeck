//! What the daily retention job removes (`[retention]` in `server.toml`, Q73 item 13).
//!
//! Every function takes the number of days the owner wrote and does nothing for 0: a kind of
//! data is only ever pruned by a value someone chose. None of them touches the collected
//! archive (the files) or the messages.

use sqlx::PgPool;

use crate::Result;

fn days(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// Daily process figures and storage samples older than `days`.
pub async fn prune_figures(pool: &PgPool, older_than_days: u32) -> Result<u64> {
    if older_than_days == 0 {
        return Ok(0);
    }
    let figures = sqlx::query(
        "DELETE FROM process_figures WHERE day < (now() AT TIME ZONE 'UTC')::date - $1",
    )
    .bind(days(older_than_days))
    .execute(pool)
    .await?
    .rows_affected();
    let samples = sqlx::query(
        "DELETE FROM storage_samples WHERE day < (now() AT TIME ZONE 'UTC')::date - $1",
    )
    .bind(days(older_than_days))
    .execute(pool)
    .await?
    .rows_affected();
    Ok(figures + samples)
}

/// Kept morning and weekly reports older than `days`.
pub async fn prune_reports(pool: &PgPool, older_than_days: u32) -> Result<u64> {
    if older_than_days == 0 {
        return Ok(0);
    }
    Ok(
        sqlx::query("DELETE FROM system_reports WHERE at < now() - make_interval(days => $1)")
            .bind(days(older_than_days))
            .execute(pool)
            .await?
            .rows_affected(),
    )
}

/// Daily token counts and chain days older than `days`.
pub async fn prune_spending(pool: &PgPool, older_than_days: u32) -> Result<u64> {
    if older_than_days == 0 {
        return Ok(0);
    }
    let spending =
        sqlx::query("DELETE FROM model_spending WHERE day < (now() AT TIME ZONE 'UTC')::date - $1")
            .bind(days(older_than_days))
            .execute(pool)
            .await?
            .rows_affected();
    let chains = sqlx::query(
        "DELETE FROM model_chain_days WHERE day < (now() AT TIME ZONE 'UTC')::date - $1",
    )
    .bind(days(older_than_days))
    .execute(pool)
    .await?
    .rows_affected();
    Ok(spending + chains)
}

/// The text of voice messages, video notes and audio older than `days`: it leaves
/// `message_media`, the shared blob table, the messages' search text (`aux_text` and `tsv`,
/// rebuilt by `hd_rebuild_aux`) and their media embeddings, all in one transaction, and the
/// row says why. The recording stays in the archive. An indexer upsert of the same file keeps
/// the row `done` with its reason, so a reindex or a redelivery does not transcribe it again.
/// Returns the messages that lost their text.
pub async fn prune_transcripts(pool: &PgPool, older_than_days: u32) -> Result<u64> {
    if older_than_days == 0 {
        return Ok(0);
    }
    let mut tx = pool.begin().await?;
    let cleared: Vec<(i64, i64)> = sqlx::query_as(
        "UPDATE message_media
            SET text = NULL, error = 'transcript removed by the retention setting',
                updated_at = now()
          WHERE type IN ('voice', 'video_note', 'audio')
            AND text IS NOT NULL
            AND date < now() - make_interval(days => $1)
      RETURNING chat_id, msg_id",
    )
    .bind(days(older_than_days))
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query(
        "DELETE FROM media_blobs
          WHERE kind = 'transcript' AND processed_at < now() - make_interval(days => $1)",
    )
    .bind(days(older_than_days))
    .execute(&mut *tx)
    .await?;
    if !cleared.is_empty() {
        let chat_ids: Vec<i64> = cleared.iter().map(|pair| pair.0).collect();
        let msg_ids: Vec<i64> = cleared.iter().map(|pair| pair.1).collect();
        sqlx::query(
            "DELETE FROM embeddings e USING UNNEST($1::bigint[], $2::bigint[]) AS k(chat_id, msg_id)
              WHERE e.chat_id = k.chat_id AND e.msg_id = k.msg_id AND e.kind = 'media'",
        )
        .bind(&chat_ids)
        .bind(&msg_ids)
        .execute(&mut *tx)
        .await?;
        sqlx::query("SELECT hd_rebuild_aux($1, $2)")
            .bind(&chat_ids)
            .bind(&msg_ids)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(cleared.len() as u64)
}
