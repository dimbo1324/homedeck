//! `messages.aux_text` and `tsv`: the text of a message's media and of the pages it links to
//! (spec F-IDX-6), searchable together with the message itself.

use sqlx::PgConnection;

use crate::error::Result;

const CHUNK: usize = 5000;

/// Rebuilds the auxiliary text of the given messages and their `tsv`. Rows whose auxiliary
/// text did not change are not written.
pub(crate) async fn rebuild(conn: &mut PgConnection, pairs: &[(i64, i64)]) -> Result<u64> {
    let mut changed = 0;
    for chunk in pairs.chunks(CHUNK) {
        let chat_ids: Vec<i64> = chunk.iter().map(|pair| pair.0).collect();
        let msg_ids: Vec<i64> = chunk.iter().map(|pair| pair.1).collect();
        let result = sqlx::query(
            "WITH aux AS (
                SELECT mx.chat_id, mx.msg_id,
                  NULLIF(left(concat_ws(E'\\n',
                    (SELECT string_agg(concat_ws(E'\\n', left(mm.text, 200000), left(mm.description, 20000)), E'\\n')
                       FROM message_media mm WHERE mm.chat_id = mx.chat_id AND mm.msg_id = mx.msg_id),
                    (SELECT string_agg(concat_ws(E'\\n', l.title, left(l.text, 2000)), E'\\n')
                       FROM message_links ml
                       JOIN links l ON l.url_hash = ml.url_hash AND l.status = 'ok'
                      WHERE ml.chat_id = mx.chat_id AND ml.msg_id = mx.msg_id)
                  ), 300000), '') AS aux_text
                FROM UNNEST($1::bigint[], $2::bigint[]) AS k(chat_id, msg_id)
                JOIN messages mx ON mx.chat_id = k.chat_id AND mx.msg_id = k.msg_id
             )
             UPDATE messages m
                SET aux_text = a.aux_text, tsv = hd_message_tsv(m.lang, m.text, a.aux_text),
                    updated_at = now()
               FROM aux a
              WHERE m.chat_id = a.chat_id AND m.msg_id = a.msg_id
                AND m.aux_text IS DISTINCT FROM a.aux_text",
        )
        .bind(chat_ids)
        .bind(msg_ids)
        .execute(&mut *conn)
        .await?;
        changed += result.rows_affected();
    }
    Ok(changed)
}
