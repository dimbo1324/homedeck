use jiff::Timestamp;
use jiff::civil::date;

use super::*;

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn observation(
    chat_id: i64,
    when: Timestamp,
    text: Option<&str>,
    sender: Option<i64>,
) -> Observation<'_> {
    Observation {
        chat_id,
        at: when,
        text,
        sender_id: sender,
        is_reply: false,
        views: 10,
        forwards: 1,
        reactions: 2,
    }
}

const TEXT: &str = "открытие счёта для нерезидентов в уругвайском банке";

#[test]
fn a_message_is_counted_into_its_chat_and_day() {
    let counters = Counters::default();
    counters.observe(&observation(
        7,
        at("2026-12-20T10:00:00Z"),
        Some(TEXT),
        Some(1),
    ));
    counters.observe(&Observation {
        is_reply: true,
        ..observation(7, at("2026-12-20T11:00:00Z"), Some(TEXT), Some(2))
    });
    let mut taken = counters.take_all();
    assert_eq!(taken.len(), 1);
    let ((day, chat), delta) = taken.remove(0);
    assert_eq!((day, chat), (date(2026, 12, 20), 7));
    assert_eq!(delta.messages, 2);
    assert_eq!(delta.replies, 1);
    assert_eq!((delta.views, delta.forwards, delta.reactions), (20, 2, 4));
    assert_eq!(delta.authors.estimate(), 2);
    assert!(delta.cms.total() > 0);
    assert!(!delta.top.is_empty());
}

#[test]
fn another_day_or_chat_is_another_delta() {
    let counters = Counters::default();
    counters.observe(&observation(1, at("2026-12-20T10:00:00Z"), None, None));
    counters.observe(&observation(1, at("2026-12-21T10:00:00Z"), None, None));
    counters.observe(&observation(2, at("2026-12-20T10:00:00Z"), None, None));
    assert_eq!(counters.live(), 3);
}

#[test]
fn a_message_without_text_or_sender_still_counts_but_adds_no_terms_or_authors() {
    let counters = Counters::default();
    counters.observe(&observation(1, at("2026-12-20T10:00:00Z"), None, None));
    let (_, delta) = counters.take_all().remove(0);
    assert_eq!(delta.messages, 1);
    assert!(delta.top.is_empty());
    assert!(delta.authors.is_empty());
}

#[test]
fn taking_empties_the_counters() {
    let counters = Counters::default();
    counters.observe(&observation(
        1,
        at("2026-12-20T10:00:00Z"),
        Some(TEXT),
        Some(1),
    ));
    assert_eq!(counters.take_all().len(), 1);
    assert_eq!(counters.live(), 0);
    assert!(counters.take_all().is_empty());
}

#[test]
fn a_delta_put_back_merges_with_what_arrived_meanwhile() {
    let counters = Counters::default();
    let when = at("2026-12-20T10:00:00Z");
    counters.observe(&observation(1, when, Some(TEXT), Some(1)));
    let mut taken = counters.take_all();
    counters.observe(&observation(1, when, Some(TEXT), Some(2)));
    let (key, delta) = taken.remove(0);
    counters.restore(key, delta);
    let (_, merged) = counters.take_all().remove(0);
    assert_eq!(merged.messages, 2);
    assert_eq!(merged.authors.estimate(), 2);
}

#[test]
fn a_delta_put_back_into_an_empty_slot_is_kept_as_it_was() {
    let counters = Counters::default();
    counters.observe(&observation(
        1,
        at("2026-12-20T10:00:00Z"),
        Some(TEXT),
        Some(1),
    ));
    let (key, delta) = counters.take_all().remove(0);
    counters.restore(key, delta);
    assert_eq!(counters.live(), 1);
}

#[test]
fn more_live_deltas_than_the_limit_is_visible_to_the_flusher() {
    let counters = Counters::default();
    for chat in 0..=(MAX_LIVE_DELTAS as i64) {
        counters.observe(&observation(chat, at("2026-12-20T10:00:00Z"), None, None));
    }
    assert!(counters.live() > MAX_LIVE_DELTAS);
}
