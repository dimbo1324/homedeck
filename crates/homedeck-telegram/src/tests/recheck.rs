use std::rc::Rc;

use homedeck_chats::record::DETECTED_RECHECK;
use homedeck_chats::{MediaInfo, MessageRecord, Record, UtcSeconds};

use super::fakes::*;
use crate::recheck::seconds_until_next;
use crate::registry::Registry;
use crate::service::collector::run_scheduler;
use crate::worker::ChatWorker;

fn recent(id: i64) -> i64 {
    now0() - 2 * 86_400 + id
}

/// Ten messages two days old, in Telegram and on disk, and a worker that is not running.
fn chat_with(
    h: &Harness,
    on_disk: &[MessageRecord],
    in_telegram: Vec<MessageRecord>,
) -> (Rc<ChatWorker<ScriptedGateway>>, std::path::PathBuf) {
    let folder = seed(h, CHAT, "Alpha", on_disk, "live", true);
    h.gateway.set_messages(CHAT, in_telegram);
    (h.worker(CHAT, "Alpha"), folder)
}

fn ten() -> Vec<MessageRecord> {
    (1..=10)
        .map(|id| message(CHAT, id, recent(id), &format!("note {id}")))
        .collect()
}

async fn compute(
    worker: &ChatWorker<ScriptedGateway>,
    folder: &std::path::Path,
) -> crate::recheck::RecheckOutcome {
    let state = state_of(folder).expect("a state");
    worker
        .compute_recheck(&state, 7, true, true)
        .await
        .expect("a recheck")
}

#[test]
fn recheck_appends_missing_messages_edits_and_deletes() {
    run(async {
        let h = harness(|_, _| {});
        let mut on_disk = ten();
        on_disk.retain(|record| record.msg_id != 6);
        let mut telegram = ten();
        telegram[2].text = "note 3, corrected".to_string();
        telegram[2].edit_date = Some(UtcSeconds(now0() - 3_600));
        telegram.retain(|record| record.msg_id != 8);
        let (worker, folder) = chat_with(&h, &on_disk, telegram);

        let outcome = compute(&worker, &folder).await;
        let kinds: Vec<String> = outcome
            .records
            .iter()
            .map(|record| match record {
                Record::Message(message) => format!("message {}", message.msg_id),
                Record::Edit(edit) => format!("edit {} {}", edit.msg_id, edit.detected_by),
                Record::Delete(delete) => {
                    format!("delete {:?} {}", delete.msg_ids, delete.detected_by)
                }
                Record::MediaSaved(_) => String::new(),
            })
            .collect();
        assert_eq!(
            kinds,
            ["edit 3 recheck", "message 6", "delete [8] recheck"],
            "{kinds:?}"
        );
        assert!(outcome.records.iter().all(|record| match record {
            Record::Edit(edit) => edit.detected_by == DETECTED_RECHECK,
            _ => true,
        }));
    });
}

#[test]
fn recheck_ignores_the_file_field_when_comparing_media() {
    run(async {
        let h = harness(|_, _| {});
        let photo = |file: Option<&str>| MediaInfo {
            kind: "photo".to_string(),
            mime: Some("image/jpeg".to_string()),
            size: Some(1000),
            file: file.map(str::to_string),
            ..MediaInfo::default()
        };
        let mut on_disk = ten();
        on_disk[3].media = Some(photo(Some("media/2026-12/4.jpg")));
        let mut telegram = ten();
        telegram[3].media = Some(photo(None));
        let (worker, folder) = chat_with(&h, &on_disk, telegram);
        assert!(compute(&worker, &folder).await.records.is_empty());
    });
}

#[test]
fn running_recheck_twice_in_a_row_writes_nothing_the_second_time() {
    run(async {
        let h = harness(|_, _| {});
        let mut on_disk = ten();
        on_disk.retain(|record| record.msg_id != 6);
        let mut telegram = ten();
        telegram[2].text = "note 3, corrected".to_string();
        telegram[2].edit_date = Some(UtcSeconds(now0() - 3_600));
        telegram.retain(|record| record.msg_id != 8);
        let (worker, folder) = chat_with(&h, &on_disk, telegram);

        worker.request_recheck(None);
        worker.do_recheck().await.expect("the first recheck");
        let after_first = records_of(&folder).len();
        assert_eq!(
            after_first,
            9 + 3,
            "a message, an edit and a delete were appended"
        );
        assert!(compute(&worker, &folder).await.records.is_empty());
        worker.do_recheck().await.expect("the second recheck");
        assert_eq!(records_of(&folder).len(), after_first);
        assert!(
            state_of(&folder)
                .expect("a state")
                .last_recheck_at
                .is_some()
        );
    });
}

#[test]
fn an_empty_window_verifies_known_ids_before_writing_deletes() {
    run(async {
        let h = harness(|_, _| {});
        let mut telegram = ten();
        telegram.retain(|record| record.msg_id != 8);
        let (worker, folder) = chat_with(&h, &ten(), telegram);
        h.gateway.blackout(true);

        let outcome = compute(&worker, &folder).await;
        assert_eq!(outcome.records.len(), 1, "{:?}", outcome.records);
        assert!(matches!(&outcome.records[0], Record::Delete(delete) if delete.msg_ids == [8]));
        assert!(outcome.warning.is_none());
        assert!(!h.gateway.calls_of("messages_by_id").is_empty());
    });
}

#[test]
fn an_empty_window_writes_nothing_when_verification_fails() {
    run(async {
        let h = harness(|_, _| {});
        let (worker, folder) = chat_with(&h, &ten(), ten());
        h.gateway.blackout(true);
        h.gateway.by_id_returns_nothing(true);

        let outcome = compute(&worker, &folder).await;
        assert!(outcome.records.is_empty());
        assert_eq!(outcome.warning, Some("recheck_verification_failed"));
    });
}

#[test]
fn a_message_left_out_of_the_window_is_not_taken_for_deleted() {
    run(async {
        let h = harness(|_, _| {});
        let mut telegram = ten();
        telegram.retain(|record| record.msg_id != 6);
        let (worker, folder) = chat_with(&h, &ten(), telegram);
        h.gateway.leave_out_of_history(8);

        let outcome = compute(&worker, &folder).await;
        assert_eq!(outcome.records.len(), 1, "{:?}", outcome.records);
        assert!(matches!(&outcome.records[0], Record::Delete(delete) if delete.msg_ids == [6]));
    });
}

#[test]
fn stale_chats_are_rechecked_at_start() {
    run(async {
        let h = harness(|_, _| {});
        let mut workers = Vec::new();
        for (index, last) in [None, Some(now0() - 2 * 86_400), Some(now0() - 3_600)]
            .into_iter()
            .enumerate()
        {
            let chat = CHAT - i64::try_from(index).expect("small");
            let folder = seed(
                &h,
                chat,
                &format!("Chat {index}"),
                &run_of(chat, 1, 3, recent(0)),
                "live",
                true,
            );
            if let Some(last) = last {
                let mut state = state_of(&folder).expect("a state");
                state.last_recheck_at = Some(UtcSeconds(last));
                homedeck_chats::state::save_state(&folder, &state).expect("saved");
            }
            workers.push(h.worker(chat, &format!("Chat {index}")));
        }
        let registry = Rc::new(Registry::default());
        workers
            .iter()
            .for_each(|worker| registry.add(Rc::clone(worker)));

        let env = Rc::clone(&h.env);
        let scheduler = {
            let registry = Rc::clone(&registry);
            tokio::task::spawn_local(async move { run_scheduler(&env, &registry).await })
        };
        nap(60).await;
        let asked: Vec<bool> = workers
            .iter()
            .map(|worker| worker.recheck_requested.get())
            .collect();
        assert_eq!(asked, [true, true, false]);
        scheduler.abort();
    });
}

#[test]
fn the_daily_time_is_local_and_survives_a_dst_change() {
    let new_york = jiff::tz::TimeZone::get("America/New_York").expect("the zone database");
    // 2026-03-07 23:00 UTC is 18:00 in New York. Clocks go forward overnight, so the next
    // 04:00 is in daylight time (UTC-4): 08:00 UTC, nine hours away, not ten.
    let night = UtcSeconds::parse("2026-03-07T23:00:00Z").expect("a date");
    assert_eq!(
        seconds_until_next("04:00", night, &new_york),
        Some(9 * 3600)
    );
    // Just after 04:00 local, the next one is a day away.
    let after = UtcSeconds::parse("2026-03-08T08:00:01Z").expect("a date");
    assert_eq!(
        seconds_until_next("04:00", after, &new_york),
        Some(24 * 3600 - 1)
    );
    // 2026-11-01 05:00 UTC is 01:00 daylight time; clocks go back at 02:00, so the next 04:00
    // is standard time (UTC-5): 09:00 UTC, four hours away, not three.
    let autumn = UtcSeconds::parse("2026-11-01T05:00:00Z").expect("a date");
    assert_eq!(
        seconds_until_next("04:00", autumn, &new_york),
        Some(4 * 3600)
    );
    let utc = jiff::tz::TimeZone::UTC;
    let noon = UtcSeconds::parse("2026-12-01T12:00:00Z").expect("a date");
    assert_eq!(seconds_until_next("04:00", noon, &utc), Some(16 * 3600));
    assert_eq!(seconds_until_next("25:00", noon, &utc), None);
}
