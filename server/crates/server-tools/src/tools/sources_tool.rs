use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::FromRow;

use super::DATA_RULE;
use crate::args::{bounded, flex_string, flex_strings, flex_usize, parse};
use crate::context::ToolContext;
use crate::error::Result;
use crate::privacy;
use crate::registry::{Tool, ToolOutcome, ToolSpec};
use crate::scope::escape_like;

pub(super) struct ListSources;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Args {
    #[serde(deserialize_with = "flex_string")]
    query: Option<String>,
    #[serde(deserialize_with = "flex_strings")]
    tags: Vec<String>,
    #[serde(deserialize_with = "flex_usize")]
    limit: Option<usize>,
    #[serde(deserialize_with = "flex_usize")]
    offset: Option<usize>,
}

#[derive(FromRow)]
struct Row {
    chat_id: i64,
    title: Option<String>,
    username: Option<String>,
    kind: Option<String>,
    tags: Vec<String>,
    message_count: i64,
    first_at: Option<jiff_sqlx::Timestamp>,
    last_at: Option<jiff_sqlx::Timestamp>,
    local_only: bool,
    enabled: bool,
    name: Option<String>,
    total: i64,
}

#[async_trait]
impl Tool for ListSources {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "list_sources".to_string(),
            description: format!(
                "List the archived chats and channels: title, chat id, tags, message count and \
                 the period they cover. Call it first when you do not know what is available. \
                 {DATA_RULE}"
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "maxLength": 200, "description": "Part of a title or @username." },
                    "tags": super::schema_tags(),
                    "limit": { "type": "integer", "minimum": 1, "maximum": 50, "default": 50 },
                    "offset": { "type": "integer", "minimum": 0, "default": 0 }
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: Args = parse(args)?;
        let access = ctx.access().await?;
        let limit = bounded(args.limit, 50, 1, ctx.env.config.search.max_results);
        let pattern = args
            .query
            .as_deref()
            .map(str::trim)
            .filter(|query| !query.is_empty())
            .map(|query| format!("%{}%", escape_like(query.trim_start_matches('@'))));
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT c.chat_id, c.title, c.username, c.kind, c.tags, c.message_count,
                    c.first_at, c.last_at, c.local_only, c.enabled,
                    (SELECT l.name FROM library_entries l WHERE l.chat_id = c.chat_id
                     ORDER BY l.added_at LIMIT 1) AS name,
                    count(*) OVER () AS total
             FROM chats c
             WHERE ($1::bigint[] IS NULL OR c.chat_id = ANY($1))
               AND ($2::text[] IS NULL OR c.tags && $2)
               AND ($3::text IS NULL OR c.title ILIKE $3 OR c.username ILIKE $3)
             ORDER BY c.message_count DESC, c.chat_id
             LIMIT $4 OFFSET $5",
        )
        .bind(access.ids().map(<[i64]>::to_vec))
        .bind((!args.tags.is_empty()).then(|| args.tags.clone()))
        .bind(pattern)
        .bind(i64::try_from(limit).unwrap_or(50))
        .bind(i64::try_from(args.offset.unwrap_or(0)).unwrap_or(0))
        .fetch_all(&ctx.env.pool)
        .await?;
        let total = rows.first().map_or(0, |row| row.total);
        let chats: Vec<i64> = rows.iter().map(|row| row.chat_id).collect();
        let items: Vec<Value> = rows
            .into_iter()
            .map(|row| {
                json!({
                    "chat_id": row.chat_id,
                    "title": row.title.as_deref().map(privacy::label),
                    "name": row.name.as_deref().map(privacy::label),
                    "username": row.username,
                    "kind": row.kind,
                    "tags": row.tags,
                    "messages": row.message_count,
                    "first_at": server_db::opt_from_db(row.first_at),
                    "last_at": server_db::opt_from_db(row.last_at),
                    "local_only": row.local_only,
                    "enabled": row.enabled,
                })
            })
            .collect();
        Ok(ToolOutcome::new(json!({ "chats": items, "total": total })).with_chats(chats))
    }
}
