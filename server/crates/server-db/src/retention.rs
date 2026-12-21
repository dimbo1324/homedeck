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
/// `message_media` and the shared blob table, and the row says why. The recording stays in
/// the archive, so the text can be made again. Returns the messages that lost their text.
pub async fn prune_transcripts(pool: &PgPool, older_than_days: u32) -> Result<u64> {
    if older_than_days == 0 {
        return Ok(0);
    }
    let mut tx = pool.begin().await?;
    let cleared = sqlx::query(
        "UPDATE message_media
            SET text = NULL, error = 'transcript removed by the retention setting',
                updated_at = now()
          WHERE type IN ('voice', 'video_note', 'audio')
            AND text IS NOT NULL
            AND date < now() - make_interval(days => $1)",
    )
    .bind(days(older_than_days))
    .execute(&mut *tx)
    .await?
    .rows_affected();
    sqlx::query(
        "DELETE FROM media_blobs
          WHERE kind = 'transcript' AND processed_at < now() - make_interval(days => $1)",
    )
    .bind(days(older_than_days))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(cleared)
}
