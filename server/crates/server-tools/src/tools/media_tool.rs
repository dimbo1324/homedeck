use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::FromRow;

use super::{DATA_RULE, locate};
use crate::args::{MessageRef, flex_usize, parse};
use crate::context::{ToolContext, marker};
use crate::error::{Result, ToolError};
use crate::privacy;
use crate::registry::{Tool, ToolOutcome, ToolSpec};

pub(super) struct GetMediaText;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Args {
    #[serde(flatten)]
    message: MessageRef,
    #[serde(deserialize_with = "flex_usize")]
    offset: Option<usize>,
}

#[derive(FromRow)]
struct MediaRow {
    kind: String,
    status: String,
    text: Option<String>,
    description: Option<String>,
    model: Option<String>,
    duration: Option<f64>,
    lang: Option<String>,
}

pub(crate) fn page_of(
    text: &str,
    offset: usize,
    page_chars: usize,
) -> (String, Option<usize>, usize) {
    let total = text.chars().count();
    let shown: String = text.chars().skip(offset).take(page_chars).collect();
    let next = (offset + page_chars < total).then_some(offset + page_chars);
    (shown, next, total)
}

#[async_trait]
impl Tool for GetMediaText {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "get_media_text".to_string(),
            description: format!(
                "The text of a message's attachment: the transcript of a voice message, video \
                 note or audio, the OCR text and description of a picture, the text of a \
                 document. Long texts come in pages; pass `next_offset` as `offset` for the next. \
                 {DATA_RULE}"
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "ref": { "type": "string", "description": "c:<chat_id>:<msg_id>, as a tool returned it." },
                    "chat": { "type": "string" },
                    "msg_id": { "type": "integer" },
                    "offset": { "type": "integer", "minimum": 0, "default": 0, "description": "Character offset into the text." }
                },
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: Args = parse(args)?;
        let (chat_id, msg_id) = locate(ctx, &args.message).await?;
        let row: MediaRow = sqlx::query_as(
            "SELECT mm.type AS kind, mm.status,
                    COALESCE(mm.text, b.text) AS text,
                    COALESCE(mm.description, b.description) AS description,
                    COALESCE(mm.model, b.model) AS model,
                    mm.duration, b.lang
             FROM message_media mm LEFT JOIN media_blobs b ON b.sha256 = mm.sha256
             WHERE mm.chat_id = $1 AND mm.msg_id = $2",
        )
        .bind(chat_id)
        .bind(msg_id)
        .fetch_optional(&ctx.env.pool)
        .await?
        .ok_or_else(|| ToolError::not_found("that message has no attachment in the archive"))?;

        let page_chars = ctx
            .env
            .config
            .search
            .max_chars_per_result
            .saturating_sub(100)
            .max(200);
        let offset = args.offset.unwrap_or(0);
        let text = row
            .text
            .as_deref()
            .map(privacy::sanitize)
            .unwrap_or_default();
        let (shown, next_offset, total_chars) = page_of(&text, offset, page_chars);
        let note = match row.status.as_str() {
            "pending" => Some("the attachment is still being processed; try again later"),
            "failed" => Some("the attachment could not be processed"),
            "skipped" => Some("this kind of attachment is not processed"),
            _ if text.is_empty() && row.description.is_none() => {
                Some("no text was found in the attachment")
            }
            _ => None,
        };
        let description = row
            .description
            .as_deref()
            .map(|description| privacy::line(description, page_chars));
        let sources = crate::sources::describe(&ctx.env.pool, &[(chat_id, msg_id)])
            .await?
            .into_values()
            .collect();
        Ok(ToolOutcome::new(json!({
            "ref": marker(chat_id, msg_id),
            "type": row.kind,
            "status": row.status,
            "model": row.model,
            "language": row.lang,
            "duration_s": row.duration,
            "description": description,
            "text": shown,
            "text_chars": total_chars,
            "offset": offset,
            "next_offset": next_offset,
            "note": note,
        }))
        .with_sources(sources)
        .with_chats(vec![chat_id]))
    }
}

#[cfg(test)]
mod tests;
