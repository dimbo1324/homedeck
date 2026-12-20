use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{DATA_RULE, locate};
use crate::args::{MessageRef, bounded, flex_usize, parse};
use crate::context::{SourceInfo, ToolContext, marker};
use crate::error::{Result, ToolError};
use crate::registry::{Tool, ToolOutcome, ToolSpec};
use crate::render::{COLUMNS, FROM, MessageRow, message_json};

const MAX_CHAIN_DEPTH: i32 = 40;

pub(super) struct GetContext;
pub(super) struct GetThread;

fn reference_schema() -> Value {
    json!({
        "ref": { "type": "string", "description": "A message as a tool returned it: c:<chat_id>:<msg_id>." },
        "chat": { "type": "string", "description": "Instead of `ref`: a chat id, @username or title." },
        "msg_id": { "type": "integer", "description": "With `chat`." }
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ContextArgs {
    #[serde(flatten)]
    message: MessageRef,
    #[serde(deserialize_with = "flex_usize")]
    before: Option<usize>,
    #[serde(deserialize_with = "flex_usize")]
    after: Option<usize>,
}

async fn fetch(
    ctx: &ToolContext,
    condition: &'static str,
    order: &'static str,
    chat_id: i64,
    msg_id: i64,
    limit: i64,
) -> Result<Vec<MessageRow>> {
    let sql =
        format!("SELECT {COLUMNS} {FROM} WHERE m.chat_id = $1 AND {condition} {order} LIMIT $3");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(chat_id)
        .bind(msg_id)
        .bind(limit)
        .fetch_all(&ctx.env.pool)
        .await?)
}

#[async_trait]
impl Tool for GetContext {
    fn spec(&self) -> ToolSpec {
        let mut properties = reference_schema();
        if let Some(map) = properties.as_object_mut() {
            map.insert(
                "before".to_string(),
                json!({ "type": "integer", "minimum": 0, "maximum": 10, "default": 3 }),
            );
            map.insert(
                "after".to_string(),
                json!({ "type": "integer", "minimum": 0, "maximum": 10, "default": 3 }),
            );
        }
        ToolSpec {
            name: "get_context".to_string(),
            description: format!(
                "The messages just before and after one message in the same chat, oldest first, \
                 with the message itself marked `this_message`. Use it to read what a hit was \
                 answering or what answered it. {DATA_RULE}"
            ),
            input_schema: json!({ "type": "object", "properties": properties, "additionalProperties": false }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: ContextArgs = parse(args)?;
        let (chat_id, msg_id) = locate(ctx, &args.message).await?;
        let before = i64::try_from(bounded(args.before, 3, 0, 10)).unwrap_or(3);
        let after = i64::try_from(bounded(args.after, 3, 0, 10)).unwrap_or(3);
        let (earlier, center, later) = tokio::try_join!(
            fetch(
                ctx,
                "m.msg_id < $2 AND m.deleted_at IS NULL AND m.service IS NULL",
                "ORDER BY m.msg_id DESC",
                chat_id,
                msg_id,
                before
            ),
            fetch(ctx, "m.msg_id = $2", "ORDER BY m.date", chat_id, msg_id, 1),
            fetch(
                ctx,
                "m.msg_id > $2 AND m.deleted_at IS NULL AND m.service IS NULL",
                "ORDER BY m.msg_id ASC",
                chat_id,
                msg_id,
                after
            ),
        )?;
        if center.is_empty() {
            return Err(ToolError::not_found("that message is not in the archive"));
        }
        let rows = earlier.into_iter().rev().chain(center).chain(later);
        let mut messages = Vec::new();
        let mut sources: Vec<SourceInfo> = Vec::new();
        for row in rows {
            let (item, source) = message_json(ctx, &row, row.msg_id == msg_id);
            messages.push(item);
            sources.push(source);
        }
        Ok(
            ToolOutcome::new(json!({ "center": marker(chat_id, msg_id), "messages": messages }))
                .with_sources(sources)
                .with_chats(vec![chat_id]),
        )
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ThreadArgs {
    #[serde(flatten)]
    message: MessageRef,
    #[serde(deserialize_with = "flex_usize")]
    limit: Option<usize>,
    #[serde(deserialize_with = "flex_usize")]
    offset: Option<usize>,
}

async fn reply_chain(ctx: &ToolContext, chat_id: i64, msg_id: i64) -> Result<Vec<i64>> {
    let rows: Vec<(i64,)> = sqlx::query_as(
        "WITH RECURSIVE up AS (
             SELECT m.msg_id, m.reply_to, 0 AS depth FROM messages m
             WHERE m.chat_id = $1 AND m.msg_id = $2
             UNION ALL
             SELECT p.msg_id, p.reply_to, up.depth + 1 FROM messages p
             JOIN up ON p.chat_id = $1 AND p.msg_id = up.reply_to
             WHERE up.depth < $3
         ), root AS (
             SELECT msg_id FROM up ORDER BY depth DESC LIMIT 1
         ), down AS (
             SELECT m.msg_id, 0 AS depth FROM messages m
             WHERE m.chat_id = $1 AND m.msg_id = (SELECT msg_id FROM root)
             UNION ALL
             SELECT c.msg_id, down.depth + 1 FROM messages c
             JOIN down ON c.chat_id = $1 AND c.reply_to = down.msg_id
             WHERE down.depth < $3
         )
         SELECT DISTINCT msg_id FROM down",
    )
    .bind(chat_id)
    .bind(msg_id)
    .bind(MAX_CHAIN_DEPTH)
    .fetch_all(&ctx.env.pool)
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

#[async_trait]
impl Tool for GetThread {
    fn spec(&self) -> ToolSpec {
        let mut properties = reference_schema();
        if let Some(map) = properties.as_object_mut() {
            map.insert(
                "limit".to_string(),
                json!({ "type": "integer", "minimum": 1, "maximum": 50, "default": 30 }),
            );
            map.insert(
                "offset".to_string(),
                json!({ "type": "integer", "minimum": 0, "default": 0 }),
            );
        }
        ToolSpec {
            name: "get_thread".to_string(),
            description: format!(
                "The whole discussion a message belongs to (the chain of replies it is part of, \
                 or its forum thread), oldest first. {DATA_RULE}"
            ),
            input_schema: json!({ "type": "object", "properties": properties, "additionalProperties": false }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: ThreadArgs = parse(args)?;
        let (chat_id, msg_id) = locate(ctx, &args.message).await?;
        let limit = i64::try_from(bounded(
            args.limit,
            30,
            1,
            ctx.env.config.search.max_results,
        ))
        .unwrap_or(30);
        let offset = i64::try_from(args.offset.unwrap_or(0).min(1000)).unwrap_or(0);
        let pool = &ctx.env.pool;

        let member: Option<(i64,)> = sqlx::query_as(
            "SELECT thread_id FROM thread_members WHERE chat_id = $1 AND msg_id = $2",
        )
        .bind(chat_id)
        .bind(msg_id)
        .fetch_optional(pool)
        .await?;
        let (rows, summary) = match member {
            Some((thread_id,)) => {
                let sql = format!(
                    "SELECT {COLUMNS} FROM thread_members tm \
                     JOIN messages m ON m.chat_id = tm.chat_id AND m.msg_id = tm.msg_id \
                     LEFT JOIN chats c ON c.chat_id = m.chat_id \
                     WHERE tm.chat_id = $1 AND tm.thread_id = $2 AND m.deleted_at IS NULL \
                     ORDER BY m.date, m.msg_id LIMIT $3 OFFSET $4"
                );
                let rows: Vec<MessageRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
                    .bind(chat_id)
                    .bind(thread_id)
                    .bind(limit)
                    .bind(offset)
                    .fetch_all(pool)
                    .await?;
                let stats: Option<(i32, i32)> = sqlx::query_as(
                    "SELECT msg_count, authors FROM threads WHERE chat_id = $1 AND thread_id = $2",
                )
                .bind(chat_id)
                .bind(thread_id)
                .fetch_optional(pool)
                .await?;
                let summary = stats
                    .map(|(messages, authors)| json!({ "messages": messages, "authors": authors }));
                (rows, summary)
            }
            None => {
                let ids = reply_chain(ctx, chat_id, msg_id).await?;
                if ids.is_empty() {
                    return Err(ToolError::not_found("that message is not in the archive"));
                }
                let sql = format!(
                    "SELECT {COLUMNS} {FROM} WHERE m.chat_id = $1 AND m.msg_id = ANY($2) \
                     AND m.deleted_at IS NULL ORDER BY m.date, m.msg_id LIMIT $3 OFFSET $4"
                );
                let rows: Vec<MessageRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
                    .bind(chat_id)
                    .bind(&ids)
                    .bind(limit)
                    .bind(offset)
                    .fetch_all(pool)
                    .await?;
                (rows, Some(json!({ "messages": ids.len() })))
            }
        };
        let mut messages = Vec::new();
        let mut sources = Vec::new();
        for row in &rows {
            let (item, source) = message_json(ctx, row, row.msg_id == msg_id);
            messages.push(item);
            sources.push(source);
        }
        Ok(ToolOutcome::new(json!({
            "requested": marker(chat_id, msg_id),
            "thread": summary,
            "offset": offset,
            "messages": messages,
        }))
        .with_sources(sources)
        .with_chats(vec![chat_id]))
    }
}
