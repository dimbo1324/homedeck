use homedeck_ai::tools::{ToolContext, ToolOutput};
use serde_json::{Value, json};

use super::format::{Line, Rendered, render, tokens};
use super::{KnowledgeToolBox, count_argument};

const MAX_AROUND: u32 = 10;
const DEFAULT_AROUND: u32 = 3;

/// `c:<chat_id>:<msg_id>`, with or without the brackets of a marker.
pub(super) fn parse_ref(text: &str) -> Option<(i64, i64)> {
    let inner = text.trim().trim_start_matches('[').trim_end_matches(']');
    let mut parts = inner.strip_prefix("c:")?.rsplitn(2, ':');
    let msg = parts.next()?.parse::<i64>().ok()?;
    let chat = parts.next()?.parse::<i64>().ok()?;
    Some((chat, msg))
}

impl KnowledgeToolBox {
    pub(super) fn get_context(&self, arguments: &Value, context: &mut ToolContext) -> ToolOutput {
        let Some((chat_id, msg_id)) = arguments["ref"].as_str().and_then(parse_ref) else {
            return ToolOutput::error("ref must look like c:<chat_id>:<msg_id>");
        };
        let before = count_argument(arguments, "before", DEFAULT_AROUND, 0, MAX_AROUND);
        let after = count_argument(arguments, "after", DEFAULT_AROUND, 0, MAX_AROUND);
        let sources = match self.sources() {
            Ok(sources) => sources,
            Err(output) => return output,
        };
        let found = sources.context(&chat_id.to_string(), msg_id, before, after);
        let found = match found {
            Ok(Some(found)) => found,
            Ok(None) => return ToolOutput::error("no such message in the archive"),
            Err(error) => return ToolOutput::error(format!("the lookup failed: {error}")),
        };
        let mut text = format!("chat: {}\n", super::privacy::label(&found.chat_title));
        let mut items = Vec::new();
        let mut citations = Vec::new();
        let mut spent = tokens(&text);
        for message in &found.messages {
            let Rendered {
                text: line,
                item,
                source,
            } = render(
                &Line {
                    chat_id: found.chat_id,
                    msg_id: message.msg_id,
                    chat_title: None,
                    date: message.date.0,
                    sender_id: message.sender_id,
                    reply_to: message.reply_to,
                    text: &message.text,
                    deleted: message.deleted,
                    edited: message.edited,
                    marked: message.is_target,
                    thread: None,
                    also_in_chats: None,
                },
                context,
            );
            let cost = tokens(&line);
            if !items.is_empty() && spent + cost > context.output_tokens {
                break;
            }
            spent += cost;
            text.push_str(&line);
            items.push(item);
            citations.push(source);
        }
        ToolOutput {
            text,
            structured: Some(json!({ "messages": items })),
            is_error: false,
            citations,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_ref;

    #[test]
    fn a_reference_is_read_with_or_without_brackets() {
        assert_eq!(
            parse_ref("c:-1001234567890:4821"),
            Some((-1_001_234_567_890, 4821))
        );
        assert_eq!(parse_ref("[c:5:6]"), Some((5, 6)));
        for bad in ["", "c:1", "c:a:2", "x:1:2", "c:1:2:3x"] {
            assert_eq!(parse_ref(bad), None, "{bad}");
        }
    }
}
