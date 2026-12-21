use std::collections::BTreeMap;

use jiff::civil::date;
use pretty_assertions::assert_eq;

use super::*;

fn found(name: &str, verdict: Verdict) -> Finding {
    Finding {
        name: name.to_string(),
        verdict,
    }
}

fn today() -> Date {
    date(2026, 12, 21)
}

fn none() -> BTreeMap<String, Date> {
    BTreeMap::new()
}

fn expiring(name: &str, on: Date) -> BTreeMap<String, Date> {
    BTreeMap::from([(name.to_string(), on)])
}

fn invalid(name: &str) -> Action {
    Action::Invalid { name: name.into() }
}

fn worked(name: &str) -> Memory {
    let mut memory = Memory::default();
    memory.observe(&found(name, Verdict::Valid), "2026-12-01T08:00:00Z");
    memory
}

#[test]
fn a_key_that_never_worked_is_listed_but_raises_nothing() {
    let mut memory = Memory::default();
    let findings = [found("groq_api_key", Verdict::Rejected)];
    memory.observe(&findings[0], "2026-12-21T08:00:00Z");
    assert!(decide(&memory, &findings, today(), &none(), 14).is_empty());
    assert_eq!(memory.0["groq_api_key"].verdict, Verdict::Rejected);
}

#[test]
fn a_secret_that_stops_working_raises_one_alert_and_not_one_a_day() {
    let mut memory = worked("groq_api_key");
    let findings = [found("groq_api_key", Verdict::Rejected)];
    let due = decide(&memory, &findings, today(), &none(), 14);
    assert_eq!(due, vec![invalid("groq_api_key")]);
    memory.remember(&due[0]);
    assert!(decide(&memory, &findings, today(), &none(), 14).is_empty());
}

#[test]
fn a_failed_delivery_is_tried_again_because_nothing_was_remembered() {
    let memory = worked("bot_token");
    let findings = [found("bot_token", Verdict::Rejected)];
    assert_eq!(decide(&memory, &findings, today(), &none(), 14).len(), 1);
    assert_eq!(decide(&memory, &findings, today(), &none(), 14).len(), 1);
}

#[test]
fn one_line_when_the_secret_works_again_and_then_nothing() {
    let mut memory = Memory::default();
    memory.remember(&invalid("gemini_api_key"));
    let ok = [found("gemini_api_key", Verdict::Valid)];
    let due = decide(&memory, &ok, today(), &none(), 14);
    assert_eq!(
        due,
        vec![Action::Recovered {
            name: "gemini_api_key".into()
        }]
    );
    memory.remember(&due[0]);
    assert!(decide(&memory, &ok, today(), &none(), 14).is_empty());
}

#[test]
fn a_check_that_could_not_be_made_neither_alerts_nor_clears() {
    let mut memory = Memory::default();
    memory.remember(&invalid("mistral_api_key"));
    for verdict in [Verdict::Unknown, Verdict::NotSet] {
        let findings = [found("mistral_api_key", verdict)];
        assert!(decide(&memory, &findings, today(), &none(), 14).is_empty());
    }
    assert!(memory.0["mistral_api_key"].alerted);
    let fresh = Memory::default();
    assert!(
        decide(
            &fresh,
            &[found("x", Verdict::Unknown)],
            today(),
            &none(),
            14
        )
        .is_empty()
    );
}

#[test]
fn an_expiry_is_warned_ahead_once_and_told_once_when_it_comes() {
    let mut memory = Memory::default();
    let on = date(2027, 1, 1);
    let dates = expiring("bot_token", on);
    assert!(decide(&memory, &[], date(2026, 12, 1), &dates, 14).is_empty());
    let soon = decide(&memory, &[], date(2026, 12, 25), &dates, 14);
    assert_eq!(
        soon,
        vec![Action::ExpiringSoon {
            name: "bot_token".into(),
            days_left: 7,
            date: on
        }]
    );
    memory.remember(&soon[0]);
    assert!(decide(&memory, &[], date(2026, 12, 28), &dates, 14).is_empty());
    let expired = decide(&memory, &[], on, &dates, 14);
    assert_eq!(
        expired,
        vec![Action::Expired {
            name: "bot_token".into(),
            date: on
        }]
    );
    memory.remember(&expired[0]);
    assert!(decide(&memory, &[], date(2027, 1, 5), &dates, 14).is_empty());
}

#[test]
fn a_new_expiry_date_starts_the_reminders_over() {
    let mut memory = Memory::default();
    memory.remember(&Action::Expired {
        name: "bot_token".into(),
        date: date(2026, 12, 1),
    });
    let later = date(2027, 6, 1);
    let due = decide(
        &memory,
        &[],
        date(2027, 5, 25),
        &expiring("bot_token", later),
        14,
    );
    assert_eq!(due.len(), 1);
}

#[test]
fn the_texts_and_details_name_the_secret_and_nothing_else() {
    assert!(invalid("groq_api_key").text().contains("groq_api_key"));
    assert_eq!(invalid("groq_api_key").details()["subject"], "groq_api_key");
    assert_eq!(invalid("x").code(), "secret_invalid");
}

#[test]
fn observing_keeps_when_the_verdict_last_changed() {
    let mut memory = Memory::default();
    memory.observe(&found("bot_token", Verdict::Valid), "2026-12-20T08:00:00Z");
    memory.observe(&found("bot_token", Verdict::Valid), "2026-12-21T08:00:00Z");
    assert_eq!(
        memory.0["bot_token"].since.as_deref(),
        Some("2026-12-20T08:00:00Z")
    );
    memory.observe(
        &found("bot_token", Verdict::Rejected),
        "2026-12-22T08:00:00Z",
    );
    assert_eq!(
        memory.0["bot_token"].since.as_deref(),
        Some("2026-12-22T08:00:00Z")
    );
}
