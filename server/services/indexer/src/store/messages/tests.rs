use super::*;
use crate::rows::Analysis;

fn message(chat_id: i64, msg_id: i64, date: i64, text: &str) -> MessageRow {
    MessageRow {
        chat_id,
        msg_id,
        date: Timestamp::from_second(date).unwrap(),
        edit_date: None,
        sender_id: None,
        text: Some(text.to_string()),
        reply_to: None,
        topic_id: None,
        grouped_id: None,
        forwarded: false,
        service: None,
        link: None,
        media: None,
        views: None,
        forwards: None,
        reactions: None,
        reactions_total: None,
        hidden_urls: None,
        analysis: Analysis::default(),
        archive_part: "2026-11_001".into(),
        links: vec![],
        media_kind: None,
    }
}

fn edit(chat_id: i64, msg_id: i64, at: i64, text: &str) -> EditRow {
    EditRow {
        chat_id,
        msg_id,
        edit_date: Timestamp::from_second(at).unwrap(),
        text: Some(text.to_string()),
        analysis: Analysis::default(),
        links: vec![],
    }
}

#[test]
fn a_message_seen_twice_in_a_batch_is_one_row_and_the_last_wins() {
    let kept = dedupe(vec![
        message(1, 1, 100, "first"),
        message(1, 2, 100, "other"),
        message(1, 1, 100, "second"),
    ]);
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0].text.as_deref(), Some("second"));
    assert_eq!(kept[1].msg_id, 2);
}

#[test]
fn the_same_id_in_another_chat_or_at_another_date_is_another_row() {
    let kept = dedupe(vec![
        message(1, 1, 100, "a"),
        message(2, 1, 100, "b"),
        message(1, 1, 200, "c"),
    ]);
    assert_eq!(kept.len(), 3);
}

#[test]
fn only_the_newest_edit_of_a_message_is_applied() {
    let edits = [
        edit(1, 1, 300, "third"),
        edit(1, 1, 100, "first"),
        edit(1, 1, 200, "second"),
        edit(1, 2, 50, "other"),
    ];
    let mut latest = latest_edits(&edits);
    latest.sort_by_key(|e| e.msg_id);
    assert_eq!(latest.len(), 2);
    assert_eq!(latest[0].text.as_deref(), Some("third"));
    assert_eq!(latest[1].msg_id, 2);
}

#[test]
fn of_two_edits_at_the_same_moment_the_later_line_wins() {
    let edits = [edit(1, 1, 100, "early line"), edit(1, 1, 100, "late line")];
    assert_eq!(latest_edits(&edits)[0].text.as_deref(), Some("late line"));
}

#[test]
fn the_conflict_clause_never_takes_back_a_newer_edit() {
    let sql = conflict_clause();
    assert!(sql.contains("ON CONFLICT (chat_id, msg_id, date)"));
    for column in ["edit_date", "text", "lang", "text_hash", "simhash", "tsv"] {
        assert!(
            sql.contains(&format!("{column} = CASE WHEN {KEEP_EDIT}")),
            "{column}"
        );
    }
    assert!(
        !sql.contains("aux_text ="),
        "the auxiliary text belongs to the enrichers"
    );
    assert!(!sql.contains("deleted_at"), "a re-read must not undelete");
}
