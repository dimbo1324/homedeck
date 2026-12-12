use std::rc::Rc;

use homedeck_chats::{MessageRecord, Record, UtcSeconds};

use super::fakes::*;
use crate::gateway::ChatEvent;
use crate::worker::ChatWorker;

const OTHER: i64 = -1_009_999_999_999;

struct Live {
    h: Harness,
    worker: Rc<ChatWorker<ScriptedGateway>>,
    folder: std::path::PathBuf,
}

/// A chat with messages 1..=10 on disk and in Telegram, its history complete, live.
async fn live_chat(
    adjust: impl FnOnce(&mut crate::settings::TelegramSettings, &mut crate::env::Limits),
) -> Live {
    let h = harness(adjust);
    let messages = run_of(CHAT, 1, 10, t0());
    let folder = seed(&h, CHAT, "Alpha", &messages, "live", true);
    h.gateway.set_messages(CHAT, messages);
    let worker = h.worker(CHAT, "Alpha");
    spawn_worker(&worker);
    let probe = folder.clone();
    assert!(
        until(60, || state_of(&probe)
            .is_some_and(|state| state.phase == "live"))
        .await
    );
    nap(2).await;
    Live { h, worker, folder }
}

fn new_event(id: i64) -> ChatEvent {
    ChatEvent::New(message(CHAT, id, t0() + id, &format!("fresh {id}")))
}

fn edited(id: i64, text: &str) -> MessageRecord {
    let mut record = message(CHAT, id, t0() + id - 1, text);
    record.edit_date = Some(UtcSeconds(now0() - 100));
    record.fetched_at = UtcSeconds(now0());
    record
}

#[test]
fn live_flushes_after_five_messages() {
    run(async {
        let live = live_chat(|_, _| {}).await;
        for id in 11..=14 {
            live.worker.submit(new_event(id));
        }
        nap(5).await;
        assert_eq!(
            message_ids(&live.folder).len(),
            10,
            "four events wait for the fifth"
        );
        live.worker.submit(new_event(15));
        nap(1).await;
        assert_eq!(message_ids(&live.folder).len(), 15);
        assert_eq!(state_of(&live.folder).expect("a state").last_id, 15);
    });
}

#[test]
fn live_flushes_after_thirty_seconds_from_the_first_event() {
    run(async {
        let live = live_chat(|_, _| {}).await;
        live.worker.submit(new_event(11));
        nap(20).await;
        live.worker.submit(new_event(12));
        nap(8).await;
        assert_eq!(
            message_ids(&live.folder).len(),
            10,
            "the clock started at the first event"
        );
        nap(3).await;
        assert_eq!(message_ids(&live.folder).len(), 12);
    });
}

#[test]
fn a_late_message_below_last_id_is_merged_into_its_month() {
    run(async {
        let h = harness(|settings, _| settings.live.flush_every_messages = 1);
        let mut kept = run_of(CHAT, 1, 10, t0());
        kept.retain(|record| record.msg_id != 6);
        let folder = seed(&h, CHAT, "Alpha", &kept, "live", true);
        h.gateway.set_messages(CHAT, kept);
        let worker = h.worker(CHAT, "Alpha");
        spawn_worker(&worker);
        assert!(
            until(60, || state_of(&folder)
                .is_some_and(|state| state.phase == "live"))
            .await
        );

        worker.submit(ChatEvent::New(message(CHAT, 6, t0() + 5, "late")));
        nap(2).await;
        assert_eq!(message_ids(&folder), (1..=10).collect::<Vec<_>>());
    });
}

#[test]
fn a_recently_written_id_is_not_written_twice() {
    run(async {
        let live = live_chat(|settings, _| settings.live.flush_every_messages = 1).await;
        live.worker.submit(new_event(11));
        nap(2).await;
        live.worker.submit(new_event(11));
        nap(2).await;
        let copies = records_of(&live.folder)
            .into_iter()
            .filter(|record| matches!(record, Record::Message(message) if message.msg_id == 11))
            .count();
        assert_eq!(copies, 1);
    });
}

#[test]
fn edits_and_deletes_become_records_when_tracked() {
    run(async {
        let live = live_chat(|settings, _| settings.live.flush_every_messages = 2).await;
        live.worker
            .submit(ChatEvent::Edited(edited(5, "corrected")));
        live.worker.submit(ChatEvent::Deleted {
            chat_id: Some(CHAT),
            msg_ids: vec![7],
        });
        nap(2).await;
        let records = records_of(&live.folder);
        assert!(records.iter().any(|record| matches!(record, Record::Edit(edit) if edit.msg_id == 5 && edit.text == "corrected" && edit.detected_by == "event")));
        assert!(records.iter().any(|record| matches!(record, Record::Delete(delete) if delete.msg_ids == [7] && delete.detected_by == "event")));
    });
}

#[test]
fn edits_are_ignored_when_tracking_is_off() {
    run(async {
        let live = live_chat(|settings, _| {
            settings.live.flush_every_messages = 2;
            settings.events.track_edits = false;
            settings.events.track_deletes = false;
        })
        .await;
        live.worker
            .submit(ChatEvent::Edited(edited(5, "corrected")));
        live.worker.submit(ChatEvent::Deleted {
            chat_id: Some(CHAT),
            msg_ids: vec![7],
        });
        nap(35).await;
        assert!(
            records_of(&live.folder)
                .iter()
                .all(|record| matches!(record, Record::Message(_)))
        );
    });
}

#[test]
fn deletes_for_another_chat_are_ignored() {
    run(async {
        let live = live_chat(|settings, _| settings.live.flush_every_messages = 2).await;
        live.worker.submit(ChatEvent::Deleted {
            chat_id: Some(OTHER),
            msg_ids: vec![7],
        });
        live.worker.submit(ChatEvent::Deleted {
            chat_id: None,
            msg_ids: vec![8],
        });
        nap(35).await;
        assert!(
            records_of(&live.folder)
                .iter()
                .all(|record| matches!(record, Record::Message(_)))
        );
    });
}

#[test]
fn overflow_triggers_catch_up_and_rechecks_affected_ids() {
    run(async {
        let live = live_chat(|_, limits| limits.max_pending_events = 3).await;
        let mut changed = run_of(CHAT, 1, 10, t0());
        changed[4] = edited(5, "corrected after the overflow");
        live.h.gateway.set_messages(CHAT, changed);
        live.h.gateway.remove_message(CHAT, 7);
        let catch_ups = live.h.gateway.calls_of("history_after").len();

        for id in 11..=13 {
            live.worker.submit(new_event(id));
        }
        live.worker
            .submit(ChatEvent::Edited(edited(5, "corrected after the overflow")));
        live.worker.submit(ChatEvent::Deleted {
            chat_id: Some(CHAT),
            msg_ids: vec![7],
        });
        nap(10).await;

        assert!(
            live.h.gateway.calls_of("history_after").len() > catch_ups,
            "a catch-up followed the overflow"
        );
        let records = records_of(&live.folder);
        assert!(records.iter().any(|record| matches!(record, Record::Edit(edit) if edit.msg_id == 5 && edit.detected_by == "recheck")));
        assert!(records.iter().any(|record| matches!(record, Record::Delete(delete) if delete.msg_ids == [7] && delete.detected_by == "recheck")));
    });
}

#[test]
fn overflow_of_the_affected_set_reports_possible_loss() {
    run(async {
        let live = live_chat(|_, limits| {
            limits.max_pending_events = 1;
            limits.affected_ids = 1;
        })
        .await;
        live.h.gateway.by_id_returns_nothing(true);
        live.worker.submit(new_event(11));
        live.worker.submit(ChatEvent::Edited(edited(5, "one")));
        live.worker.submit(ChatEvent::Edited(edited(6, "two")));
        nap(5).await;
        assert!(live.worker.status().possible_loss_since.is_some());
    });
}

#[test]
fn reconcile_runs_every_ten_minutes() {
    run(async {
        let live = live_chat(|_, _| {}).await;
        let first = live.h.gateway.calls_of("history_after");
        nap(700).await;
        let all = live.h.gateway.calls_of("history_after");
        assert!(all.len() > first.len(), "a reconcile catch-up ran");
        let start = first.last().expect("a first catch-up").at;
        assert!(
            all[first.len()].at - start >= 590.0,
            "not before ten minutes: {all:?}"
        );
        assert!(
            all[first.len()].at - start <= 640.0,
            "not much after: {all:?}"
        );
    });
}
