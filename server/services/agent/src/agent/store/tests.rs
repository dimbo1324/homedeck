use serde_json::json;

use super::*;

#[test]
fn an_empty_scope_column_reads_as_a_fresh_state() {
    let state: ConversationState = serde_json::from_value(json!({})).unwrap();
    assert_eq!(state.chat_ids, None);
    assert_eq!(state.period, None);
    assert!(state.aliases.is_empty() && state.returned.is_empty());
}

#[test]
fn the_state_round_trips() {
    let state = ConversationState {
        chat_ids: Some(vec![1, 2]),
        period: Some("last week".to_string()),
        aliases: vec![(900, 1)],
        returned: vec![(1, 5)],
    };
    let back: ConversationState =
        serde_json::from_value(serde_json::to_value(&state).unwrap()).unwrap();
    assert_eq!(back.chat_ids, state.chat_ids);
    assert_eq!(back.aliases, state.aliases);
    assert_eq!(back.returned, state.returned);
}

#[test]
fn the_set_of_returned_messages_is_capped_keeping_the_newest() {
    let mut state = ConversationState {
        returned: (0..(RETURNED_CAP as i64 + 10)).map(|n| (1, n)).collect(),
        ..ConversationState::default()
    };
    state.cap();
    assert_eq!(state.returned.len(), RETURNED_CAP);
    assert_eq!(state.returned[0], (1, 10));
    let mut small = ConversationState {
        returned: vec![(1, 1)],
        ..ConversationState::default()
    };
    small.cap();
    assert_eq!(small.returned.len(), 1);
}
