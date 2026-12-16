use homedeck_ai::tools::{ToolContext, ToolOutput};
use serde_json::{Value, json};

use super::KnowledgeToolBox;
use super::context_tool::parse_ref;
use super::format::{Line, Rendered, render, tokens};
use crate::index::MAX_LIMIT;

const DEFAULT_THREAD_LIMIT: u64 = 50;

impl KnowledgeToolBox {
    pub(super) fn get_thread(&self, arguments: &Value, context: &mut ToolContext) -> ToolOutput {
        let Some((chat_id, msg_id)) = arguments["ref"].as_str().and_then(parse_ref) else {
            return ToolOutput::error("ref must look like c:<chat_id>:<msg_id>");
        };
        let limit = arguments["limit"]
            .as_u64()
            .unwrap_or(DEFAULT_THREAD_LIMIT)
            .clamp(1, u64::from(MAX_LIMIT))
            .min(u64::from(context.privacy.max_results_per_call).max(1)) as u32;
        let offset = arguments["offset"]
            .as_u64()
            .unwrap_or(0)
            .min(u64::from(u32::MAX)) as u32;
        let sources = match self.sources() {
            Ok(sources) => sources,
            Err(output) => return output,
        };
        let thread = match sources.thread(&chat_id.to_string(), msg_id, limit, offset) {
            Ok(Some(thread)) => thread,
            Ok(None) => return ToolOutput::error("no such message in the archive"),
            Err(error) => return ToolOutput::error(format!("the lookup failed: {error}")),
        };
        let mut text = format!(
            "chat: {}\nthread root: {} · {} messages\n",
            super::privacy::label(&thread.chat_title),
            thread.thread_id,
            thread.total
        );
        let mut items = Vec::new();
        let mut citations = Vec::new();
        let mut spent = tokens(&text) + 24;
        for message in &thread.messages {
            let Rendered {
                text: line,
                item,
                source,
            } = render(
                &Line {
                    chat_id: thread.chat_id,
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
        let shown = items.len() as u64;
        let next = u64::from(offset) + shown;
        text.push_str(&format!("shown: {shown} (offset {offset})\n"));
        if thread.total > next && shown > 0 {
            text.push_str(&format!("more: offset={next}\n"));
        }
        ToolOutput {
            text,
            structured: Some(json!({
                "thread_root": thread.thread_id,
                "total": thread.total,
                "shown": shown,
                "messages": items,
            })),
            is_error: false,
            citations,
        }
    }
}
