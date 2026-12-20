use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{DATA_RULE, period_json};
use crate::args::parse;
use crate::context::ToolContext;
use crate::error::Result;
use crate::registry::{Tool, ToolOutcome, ToolSpec};

pub(super) struct ResolvePeriod;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Args {
    text: String,
}

#[async_trait]
impl Tool for ResolvePeriod {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "resolve_period".to_string(),
            description: format!(
                "Convert a time range written in words (any language: 'last week', 'прошлая \
                 неделя', 'desde octubre', '2026-11-01..2026-11-15', 'day', 'week', 'month') into \
                 exact start and end in the owner's time zone. The program does the calendar \
                 maths; never compute dates yourself. {DATA_RULE}"
            ),
            input_schema: json!({
                "type": "object",
                "properties": { "text": { "type": "string", "minLength": 1, "maxLength": 200 } },
                "required": ["text"],
                "additionalProperties": false
            }),
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome> {
        let args: Args = parse(args)?;
        let period = ctx.resolve_period(&args.text)?;
        let mut value = period_json(ctx, &period);
        if let Some(map) = value.as_object_mut() {
            map.insert(
                "zone".to_string(),
                json!(ctx.env.zone.iana_name().unwrap_or("UTC")),
            );
        }
        Ok(ToolOutcome::new(value))
    }
}
