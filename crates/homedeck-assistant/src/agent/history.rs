//! The stored turns as the messages a provider accepts.

use std::collections::HashSet;

use homedeck_ai::chat::{Block, ChatMessage, Role};

use crate::store::{StoredTurn, TurnRole};

pub(crate) fn messages_of(turns: &[StoredTurn]) -> Vec<ChatMessage> {
    let mut messages: Vec<ChatMessage> = Vec::new();
    for turn in turns {
        if turn.blocks.is_empty() {
            continue;
        }
        let role = match turn.role {
            TurnRole::Assistant => Role::Assistant,
            TurnRole::User | TurnRole::Tool => Role::User,
        };
        messages.push(ChatMessage {
            role,
            blocks: turn.blocks.clone(),
        });
    }
    repair(messages)
}

/// A call nobody answered (the answer was stopped between the call and its result) is dropped
/// with its text kept, and two messages of one role in a row are made one: a provider refuses
/// both.
fn repair(messages: Vec<ChatMessage>) -> Vec<ChatMessage> {
    let mut answered: HashSet<String> = HashSet::new();
    for message in &messages {
        for block in &message.blocks {
            if let Block::ToolResult { call_id, .. } = block {
                answered.insert(call_id.clone());
            }
        }
    }
    let mut called: HashSet<String> = HashSet::new();
    for message in &messages {
        for block in &message.blocks {
            if let Block::ToolCall { id, .. } = block {
                called.insert(id.clone());
            }
        }
    }
    let mut repaired: Vec<ChatMessage> = Vec::new();
    for mut message in messages {
        message.blocks.retain(|block| match block {
            Block::ToolCall { id, .. } => answered.contains(id),
            Block::ToolResult { call_id, .. } => called.contains(call_id),
            Block::Text { .. } => true,
        });
        if message.blocks.is_empty() {
            continue;
        }
        match repaired.last_mut() {
            Some(last) if last.role == message.role => last.blocks.extend(message.blocks),
            _ => repaired.push(message),
        }
    }
    repaired
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TurnStatus;

    fn turn(role: TurnRole, blocks: Vec<Block>) -> StoredTurn {
        StoredTurn {
            id: 0,
            seq: 0,
            role,
            blocks,
            status: TurnStatus::Ok,
            input_tokens: None,
            output_tokens: None,
            created_at: 0,
        }
    }

    fn call(id: &str) -> Block {
        Block::ToolCall {
            id: id.to_string(),
            name: "t".to_string(),
            arguments: serde_json::json!({}),
        }
    }

    #[test]
    fn an_unanswered_call_is_dropped_and_its_text_kept() {
        let turns = [
            turn(TurnRole::User, vec![Block::text("q")]),
            turn(TurnRole::Assistant, vec![Block::text("looking"), call("a")]),
            turn(TurnRole::User, vec![Block::text("again")]),
        ];
        let messages = messages_of(&turns);
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1].blocks, vec![Block::text("looking")]);
    }

    #[test]
    fn answered_calls_stay_and_empty_turns_vanish() {
        let result = Block::ToolResult {
            call_id: "a".to_string(),
            content: "r".to_string(),
            is_error: false,
        };
        let turns = [
            turn(TurnRole::User, vec![Block::text("q")]),
            turn(TurnRole::Assistant, vec![call("a")]),
            turn(TurnRole::Tool, vec![result]),
            turn(TurnRole::Tool, vec![]),
            turn(TurnRole::Assistant, vec![Block::text("done")]),
        ];
        assert_eq!(messages_of(&turns).len(), 4);
    }

    #[test]
    fn two_user_messages_in_a_row_become_one() {
        let turns = [
            turn(TurnRole::User, vec![Block::text("one")]),
            turn(TurnRole::User, vec![Block::text("two")]),
        ];
        let messages = messages_of(&turns);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].blocks.len(), 2);
    }
}
