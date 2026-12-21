//! Token estimates for a reply that carried no usage block. Deliberately on the high side:
//! over-counting makes the guard earlier by a little, under-counting makes it blind.

use crate::llm::{ChatMessage, ChatRequest};

/// Cyrillic text runs near two characters to a token and English near four; three keeps an
/// estimate from under-counting the owner's mostly Russian chats.
pub(crate) const CHARS_PER_TOKEN: usize = 3;

fn tokens_of(chars: usize) -> u64 {
    u64::try_from(chars.div_ceil(CHARS_PER_TOKEN)).unwrap_or(u64::MAX)
}

fn message_chars(message: &ChatMessage) -> usize {
    let text = message
        .content
        .as_deref()
        .map_or(0, |text| text.chars().count());
    let calls: usize = message.tool_calls.iter().flatten().fold(0, |sum, call| {
        sum + call.function.name.chars().count() + call.function.arguments.chars().count()
    });
    text + calls
}

pub fn estimate_prompt_tokens(request: &ChatRequest) -> u64 {
    let messages: usize = request.messages.iter().map(message_chars).sum();
    let tools: usize = request
        .tools
        .iter()
        .map(|tool| tool.to_string().len())
        .sum();
    tokens_of(messages + tools)
}

pub fn estimate_completion_tokens(message: &ChatMessage) -> u64 {
    tokens_of(message_chars(message))
}
