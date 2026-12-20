use jiff::Timestamp;

use super::*;
use crate::messages::MessageRow;

fn row(sender: Option<i64>, seconds: i64) -> MessageRow {
    MessageRow {
        chat_id: 1,
        msg_id: 10,
        date: jiff_sqlx::Timestamp::from(Timestamp::from_second(1_800_000_000 + seconds).unwrap()),
        text: Some("text".to_string()),
        sender_id: sender,
        reply_to: None,
        topic_id: None,
        thread_id: None,
        service: None,
        text_hash: None,
        simhash: None,
        views: None,
        forwards: None,
        reactions_total: None,
        deleted_at: None,
    }
}

fn previous(sender: Option<i64>) -> Previous {
    Previous {
        sender_id: sender,
        date: jiff_sqlx::Timestamp::from(Timestamp::from_second(1_800_000_000).unwrap()),
        root: 3,
    }
}

#[test]
fn the_same_sender_within_three_minutes_continues_the_conversation() {
    assert!(same_conversation(&previous(Some(1)), &row(Some(1), 180)));
    assert!(same_conversation(&previous(Some(1)), &row(Some(1), 0)));
}

#[test]
fn a_gap_over_three_minutes_ends_it() {
    assert!(!same_conversation(&previous(Some(1)), &row(Some(1), 181)));
}

#[test]
fn another_sender_does_not_continue_it() {
    assert!(!same_conversation(&previous(Some(1)), &row(Some(2), 10)));
}

#[test]
fn a_message_without_a_sender_never_continues_one() {
    assert!(!same_conversation(&previous(None), &row(None, 10)));
}
