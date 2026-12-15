//! Making a long history fit: first the results of old tool calls shrink to a line, then whole
//! old exchanges go (the first question and the latest ones stay), and when even that does not
//! fit the conversation is too long.

use std::collections::HashMap;

use homedeck_ai::chat::{Block, ChatMessage, Role};

pub(crate) fn tokens_of(message: &ChatMessage) -> u64 {
    let text = serde_json::to_string(message).unwrap_or_default();
    homedeck_tokens::estimate_tokens_fallback(text.len() as u64)
}

pub(crate) fn tokens_of_text(text: &str) -> u64 {
    homedeck_tokens::estimate_tokens_fallback(text.len() as u64)
}

fn total(messages: &[ChatMessage]) -> u64 {
    messages.iter().map(tokens_of).sum()
}

fn starts_exchange(message: &ChatMessage) -> bool {
    message.role == Role::User
        && message
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Text { .. }))
        && !message
            .blocks
            .iter()
            .any(|block| matches!(block, Block::ToolResult { .. }))
}

fn exchange_starts(messages: &[ChatMessage]) -> Vec<usize> {
    messages
        .iter()
        .enumerate()
        .filter(|(_, message)| starts_exchange(message))
        .map(|(index, _)| index)
        .collect()
}

fn shrink_results(
    messages: &mut [ChatMessage],
    upto: usize,
    fits: impl Fn(&[ChatMessage]) -> bool,
) {
    let mut names: HashMap<String, String> = HashMap::new();
    for message in messages.iter() {
        for block in &message.blocks {
            if let Block::ToolCall { id, name, .. } = block {
                names.insert(id.clone(), name.clone());
            }
        }
    }
    for index in 0..upto.min(messages.len()) {
        for block in &mut messages[index].blocks {
            if let Block::ToolResult {
                call_id, content, ..
            } = block
            {
                let name = names.get(call_id).map_or("a tool", String::as_str);
                let lines = content.lines().count();
                let short =
                    format!("{name} returned a result of {lines} lines (hidden to save space)");
                if content.len() > short.len() {
                    *content = short;
                }
            }
        }
        if fits(messages) {
            return;
        }
    }
}

/// `budget` is what the messages may take after the system prompt and the tools were counted.
pub(crate) fn compact(messages: &[ChatMessage], budget: u64) -> Result<Vec<ChatMessage>, ()> {
    let mut messages = messages.to_vec();
    if total(&messages) <= budget {
        return Ok(messages);
    }
    let starts = exchange_starts(&messages);
    let last = starts.last().copied().unwrap_or(0);
    shrink_results(&mut messages, last, |all| total(all) <= budget);
    if total(&messages) <= budget {
        return Ok(messages);
    }
    loop {
        let starts = exchange_starts(&messages);
        if starts.len() <= 2 {
            break;
        }
        messages.drain(starts[1]..starts[2]);
        if total(&messages) <= budget {
            return Ok(messages);
        }
    }
    let len = messages.len();
    shrink_results(&mut messages, len.saturating_sub(1), |all| {
        total(all) <= budget
    });
    if total(&messages) <= budget {
        Ok(messages)
    } else {
        Err(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchange(n: usize) -> Vec<ChatMessage> {
        vec![
            ChatMessage::user_text(format!("question {n}")),
            ChatMessage {
                role: Role::Assistant,
                blocks: vec![Block::ToolCall {
                    id: format!("c{n}"),
                    name: "search_messages".to_string(),
                    arguments: serde_json::json!({}),
                }],
            },
            ChatMessage {
                role: Role::User,
                blocks: vec![Block::ToolResult {
                    call_id: format!("c{n}"),
                    content: format!("result {n}\n{}", "line of results\n".repeat(200)),
                    is_error: false,
                }],
            },
            ChatMessage {
                role: Role::Assistant,
                blocks: vec![Block::text(format!("answer {n}"))],
            },
        ]
    }

    fn history(count: usize) -> Vec<ChatMessage> {
        (1..=count).flat_map(exchange).collect()
    }

    #[test]
    fn a_history_that_fits_is_left_alone() {
        let messages = history(2);
        assert_eq!(compact(&messages, u64::MAX).unwrap(), messages);
    }

    #[test]
    fn old_results_shrink_before_anything_is_dropped() {
        let messages = history(3);
        let budget = total(&messages) - 1000;
        let compacted = compact(&messages, budget).unwrap();
        assert_eq!(compacted.len(), messages.len());
        let shrunk = compacted.iter().any(|m| {
            m.blocks.iter().any(|b| matches!(b, Block::ToolResult { content, .. } if content.contains("hidden to save space")))
        });
        assert!(shrunk);
        let last = &compacted[compacted.len() - 2].blocks[0];
        assert!(
            matches!(last, Block::ToolResult { content, .. } if content.starts_with("result 3"))
        );
    }

    #[test]
    fn old_exchanges_go_but_the_first_and_the_latest_stay() {
        let messages = history(6);
        let budget = tokens_of(&messages[0]) * 14;
        let compacted = compact(&messages, budget).unwrap();
        assert!(compacted.len() < messages.len());
        assert_eq!(compacted[0], messages[0]);
        assert_eq!(compacted.last(), messages.last());
        let starts = exchange_starts(&compacted);
        assert!(starts.len() >= 2);
    }

    #[test]
    fn what_cannot_fit_is_reported() {
        assert!(compact(&history(2), 5).is_err());
    }
}
