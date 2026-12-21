//! `messages.aux_text` and `tsv`: the text of a message's media and of the pages it links to
//! (spec F-IDX-6), searchable together with the message itself.

use sqlx::PgConnection;

use crate::error::Result;

const CHUNK: usize = 5000;

/// Rebuilds the auxiliary text of the given messages and their `tsv`. Rows whose auxiliary
/// text did not change are not written (`hd_rebuild_aux`, migration 0008).
pub(crate) async fn rebuild(conn: &mut PgConnection, pairs: &[(i64, i64)]) -> Result<u64> {
    let mut changed = 0;
    for chunk in pairs.chunks(CHUNK) {
        let chat_ids: Vec<i64> = chunk.iter().map(|pair| pair.0).collect();
        let msg_ids: Vec<i64> = chunk.iter().map(|pair| pair.1).collect();
        let (count,): (i64,) = sqlx::query_as("SELECT hd_rebuild_aux($1, $2)")
            .bind(chat_ids)
            .bind(msg_ids)
            .fetch_one(&mut *conn)
            .await?;
        changed += u64::try_from(count).unwrap_or(0);
    }
    Ok(changed)
}
