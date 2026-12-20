//! What a citation shows for messages a conversation saw in an earlier turn.

use std::collections::HashMap;

use server_db::PgPool;

use crate::context::SourceInfo;
use crate::error::Result;
use crate::privacy;
use crate::render::fetch_messages;

pub async fn describe(
    pool: &PgPool,
    keys: &[(i64, i64)],
) -> Result<HashMap<(i64, i64), SourceInfo>> {
    let rows = fetch_messages(pool, keys).await?;
    Ok(rows
        .into_iter()
        .map(|(key, row)| {
            let snippet = privacy::line(row.body(), crate::render::SNIPPET_CHARS);
            (key, row.source(&snippet))
        })
        .collect())
}
