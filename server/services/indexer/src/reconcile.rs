//! The hourly check (spec F-IDX-8): what `state.json` says each part holds, against what the
//! database recorded and holds. A part read to the byte its state describes must agree on
//! the record count and on the lowest and highest message id; any that does not is reset and
//! read again. A part that is merely behind is the poller's to catch up and is only counted.

use std::collections::HashMap;

use crate::engine::Engine;
use crate::error::Result;
use crate::scan;
use crate::store::progress;

#[derive(Debug, Default)]
pub(crate) struct Report {
    pub(crate) chats: usize,
    pub(crate) mismatched_parts: usize,
    pub(crate) lagging_parts: usize,
}

type Bounds = (Option<i64>, Option<i64>);

/// Resets the parts that disagree and forgets those chats' state hashes. The caller holds
/// the engine's exclusive lock.
pub(crate) async fn run(engine: &Engine) -> Result<Report> {
    let root = engine.root.clone();
    let scanned = tokio::task::spawn_blocking(move || scan::scan(&root)).await??;

    let progress_rows: Vec<(i64, String, i64, i64)> = sqlx::query_as(
        "SELECT chat_id, part, bytes_indexed, records_indexed FROM archive_progress",
    )
    .fetch_all(&engine.pool)
    .await?;
    let recorded: HashMap<(i64, String), (i64, i64)> = progress_rows
        .into_iter()
        .map(|(chat, part, bytes, records)| ((chat, part), (bytes, records)))
        .collect();

    let bound_rows: Vec<(i64, String, Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT chat_id, archive_part, min(msg_id), max(msg_id) FROM messages
         WHERE archive_part IS NOT NULL GROUP BY chat_id, archive_part",
    )
    .fetch_all(&engine.pool)
    .await?;
    let bounds: HashMap<(i64, String), Bounds> = bound_rows
        .into_iter()
        .map(|(chat, part, low, high)| ((chat, part), (low, high)))
        .collect();

    let mut report = Report {
        chats: scanned.chats.len(),
        ..Report::default()
    };
    for snapshot in &scanned.chats {
        let chat_id = snapshot.state.chat_id;
        let mut bad: Vec<String> = Vec::new();
        for (key, chunk) in &snapshot.state.chunks {
            let name = format!("{key}.jsonl");
            let Some((bytes, records)) = recorded.get(&(chat_id, name.clone())).copied() else {
                report.lagging_parts += 1;
                continue;
            };
            let state_bytes = i64::try_from(chunk.bytes).unwrap_or(i64::MAX);
            if bytes < state_bytes {
                report.lagging_parts += 1;
                continue;
            }
            let records_agree = records == i64::try_from(chunk.records).unwrap_or(i64::MAX);
            let ids_agree = chunk.first_id == 0
                || bounds.get(&(chat_id, key.clone())).copied()
                    == Some((Some(chunk.first_id), Some(chunk.last_id)));
            if bytes > state_bytes || !records_agree || !ids_agree {
                bad.push(name);
            }
        }
        if !bad.is_empty() {
            tracing::warn!(
                chat_id,
                parts = bad.len(),
                "a part disagrees with the database; it will be read again"
            );
            report.mismatched_parts += bad.len();
            progress::reset_parts(&engine.pool, chat_id, bad).await?;
            progress::invalidate_state(&engine.pool, vec![chat_id]).await?;
        }
    }
    Ok(report)
}
