use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use server_common::events::DigestBuildJob;
use server_common::subjects;
use server_db::settings;
use sqlx::FromRow;

use super::{DATA_RULE, period_json, schema_chats, schema_period, schema_tags};
use crate::args::{bounded, flex_string, flex_strings, flex_usize, parse};
use crate::context::{Access, ToolContext};
use crate::error::{Result, ToolError};
use crate::privacy;
use crate::registry::{Tool, ToolOutcome, ToolSpec};
use crate::scope::resolve_chats_and_tags;

const STYLE_CHARS: usize = 100;
const PREVIEW_CHARS: usize = 400;
const STATUSES: [&str; 6] = [
    "building",
    "draft",
    "approved",
    "published",
    "rejected",
    "failed",
];

pub(super) struct DraftDigest;
pub(super) struct ListDigests;

#[derive(Deserialize, Default)]
#[serde(default)]
struct DraftArgs {
    #[serde(deserialize_with = "flex_string")]
    period: Option<String>,
    #[serde(deserialize_with = "flex_string")]
    target: Option<String>,
    #[serde(deserialize_with = "flex_string")]
    style: Option<String>,
    #[serde(deserialize_with = "flex_strings")]
    chats: Vec<String>,
    #[serde(deserialize_with = "flex_strings")]
    tags: Vec<String>,
}

#[async_trait]
impl Tool for DraftDigest {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "draft_digest".to_string(),
            description: format!(
                "Ask for a digest DRAFT of a period. This only requests a draft: nothing is \
                 published, and the owner reads, edits and publishes (or rejects) it from the \
                 bot. Use it only when the user explicitly asks to prepare a digest. {DATA_RULE}"
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "period": schema_period(),
                    "target": { "type": "string", "maxLength": 200, "description": "The channel the owner would publish to; the configured default when omitted." },
                    "style": { "type": "string", "maxLength": STYLE_CHARS, "description": "A few words on tone or focus." },
                    "chats": schema_chats(),
                    "tags": schema_tags()
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: DraftArgs = parse(args)?;
        let pool = &ctx.env.pool;
        let period = match ctx.period(args.period.as_deref())? {
            Some(period) => period,
            None => ctx.resolve_period("week")?,
        };
        let access = ctx.access().await?;
        let chat_ids = match (
            resolve_chats_and_tags(pool, &args.chats, &args.tags).await?,
            &access,
        ) {
            (Some(ids), access) => match access.narrow(ids) {
                Access::Only(ids) => ids,
                Access::All => Vec::new(),
            },
            (None, Access::Only(ids)) => ids.clone(),
            (None, Access::All) => Vec::new(),
        };
        if matches!(access, Access::Only(_)) && chat_ids.is_empty() {
            return Err(ToolError::not_found(
                "there is no readable chat to build a digest from",
            ));
        }
        let target = match args
            .target
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            Some(target) => target.to_string(),
            None => settings::get::<String>(pool, settings::keys::DIGEST_DEFAULT_TARGET)
                .await?
                .filter(|target| !target.trim().is_empty())
                .unwrap_or_else(|| ctx.env.config.digest.default_target.clone()),
        };
        if target.trim().is_empty() {
            return Err(ToolError::invalid(
                "there is no target channel: pass `target` or set digest.default_target",
            ));
        }
        let style = args
            .style
            .as_deref()
            .map(|style| privacy::line(style, STYLE_CHARS))
            .filter(|style| !style.is_empty());
        let job = DigestBuildJob {
            period_from: period.from,
            period_to: period.to,
            target: target.clone(),
            chat_tags: Vec::new(),
            chat_ids: chat_ids.clone(),
            style,
            requested_by: ctx.actor.clone(),
            schedule: None,
        };
        ctx.env
            .bus
            .emit(subjects::JOB_DIGEST_BUILD, subjects::JOB_DIGEST_BUILD, &job)
            .await?;
        let audited = server_db::audit::record(
            pool,
            &ctx.actor,
            &ctx.channel,
            "digest.draft",
            json!({ "period": period.label, "target": target, "chats": chat_ids.len() }),
            "requested",
        )
        .await;
        if let Err(error) = audited {
            tracing::warn!(%error, "the digest request was not audited");
        }
        Ok(ToolOutcome::new(json!({
            "requested": true,
            "message": "draft requested; the owner publishes from the bot",
            "period": period_json(ctx, &period),
            "target": target,
            "chats": if chat_ids.is_empty() { json!("all") } else { json!(chat_ids.len()) },
        })))
    }
}

/// Whether the caller may read the text of a digest: every chat behind its items must be
/// readable by the caller. A digest built from a `local_only` chat is not shown to a caller
/// whose model is a cloud one; one whose items record no chats cannot be vouched for.
pub(crate) fn digest_visible(access: &Access, items: &Value) -> bool {
    if matches!(access, Access::All) {
        return true;
    }
    let Some(items) = items.as_array().filter(|items| !items.is_empty()) else {
        return true;
    };
    items.iter().all(|item| {
        item.get("chat_ids")
            .and_then(Value::as_array)
            .is_some_and(|ids| {
                !ids.is_empty()
                    && ids
                        .iter()
                        .all(|id| id.as_i64().is_some_and(|id| access.allows(id)))
            })
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ListArgs {
    #[serde(deserialize_with = "flex_string")]
    status: Option<String>,
    #[serde(deserialize_with = "flex_usize")]
    limit: Option<usize>,
}

#[derive(FromRow)]
struct DigestRow {
    id: i64,
    status: String,
    period_from: jiff_sqlx::Timestamp,
    period_to: jiff_sqlx::Timestamp,
    target_chat: String,
    model: Option<String>,
    created_at: jiff_sqlx::Timestamp,
    decided_at: Option<jiff_sqlx::Timestamp>,
    content_md: Option<String>,
    items: Value,
}

#[async_trait]
impl Tool for ListDigests {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "list_digests".to_string(),
            description: format!(
                "The digests the system built: drafts waiting for the owner and the ones already \
                 decided or published, newest first, with their item titles. {DATA_RULE}"
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "status": { "type": "string", "enum": STATUSES },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 20, "default": 10 }
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: ListArgs = parse(args)?;
        let status = match args
            .status
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
        {
            Some(status) if !status.is_empty() => {
                if !STATUSES.contains(&status.as_str()) {
                    return Err(ToolError::invalid(format!(
                        "`status` is one of {}",
                        STATUSES.join(", ")
                    )));
                }
                Some(status)
            }
            _ => None,
        };
        let limit = i64::try_from(bounded(args.limit, 10, 1, 20)).unwrap_or(10);
        let access = ctx.access().await?;
        let rows: Vec<DigestRow> = sqlx::query_as(
            "SELECT id, status, period_from, period_to, target_chat, model, created_at, decided_at,
                    content_md, items
             FROM digests WHERE ($1::text IS NULL OR status = $1)
             ORDER BY created_at DESC LIMIT $2",
        )
        .bind(status)
        .bind(limit)
        .fetch_all(&ctx.env.pool)
        .await?;
        let digests: Vec<Value> = rows
            .into_iter()
            .map(|row| {
                let visible = digest_visible(&access, &row.items);
                let titles: Vec<String> = row
                    .items
                    .as_array()
                    .filter(|_| visible)
                    .map(|items| {
                        items
                            .iter()
                            .filter(|item| {
                                item.get("removed").and_then(Value::as_bool) != Some(true)
                            })
                            .filter_map(|item| item.get("title").and_then(Value::as_str))
                            .take(10)
                            .map(privacy::label)
                            .collect()
                    })
                    .unwrap_or_default();
                json!({
                    "id": row.id,
                    "status": row.status,
                    "period_from": server_db::from_db(row.period_from),
                    "period_to": server_db::from_db(row.period_to),
                    "target": row.target_chat,
                    "model": row.model,
                    "created_at": server_db::from_db(row.created_at),
                    "decided_at": server_db::opt_from_db(row.decided_at),
                    "item_titles": titles,
                    "preview": row
                        .content_md
                        .as_deref()
                        .filter(|_| visible)
                        .map(|text| privacy::line(text, PREVIEW_CHARS)),
                    "content_withheld": !visible,
                })
            })
            .collect();
        Ok(ToolOutcome::new(json!({ "digests": digests })))
    }
}

#[cfg(test)]
mod tests;
