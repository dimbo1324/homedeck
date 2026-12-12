use std::cell::RefCell;
use std::rc::Rc;

use super::fakes::*;

#[test]
fn an_empty_folder_starts_with_head_backfill() {
    run(async {
        let h = harness(|_, _| {});
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 30, t0()));
        let worker = h.worker(CHAT, "Alpha");
        let _task = spawn_worker(&worker);
        let folder = h.folder_of(CHAT, "Alpha");
        assert!(
            until(60, || state_of(&folder)
                .is_some_and(|state| state.phase == "live"))
            .await
        );

        let calls = h.gateway.calls();
        assert_eq!(calls[0].name, "newest_id");
        assert_eq!(calls[1].name, "history_before");
        assert_eq!(calls[1].before, None);
        assert_eq!(message_ids(&folder), (1..=30).collect::<Vec<_>>());
        assert_eq!(state_of(&folder).expect("a state").last_id, 30);
    });
}

#[test]
fn an_existing_folder_recovers_then_catches_up() {
    run(async {
        let h = harness(|_, _| {});
        let folder = seed(&h, CHAT, "Alpha", &run_of(CHAT, 1, 10, t0()), "live", true);
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 15, t0()));
        let worker = h.worker(CHAT, "Alpha");
        let _task = spawn_worker(&worker);
        assert!(
            until(60, || state_of(&folder)
                .is_some_and(|state| state.last_id == 15))
            .await
        );

        assert!(
            h.gateway.calls_of("history_before").is_empty(),
            "no head backfill expected"
        );
        assert_eq!(h.gateway.calls_of("history_after")[0].after, 10);
        assert_eq!(message_ids(&folder), (1..=15).collect::<Vec<_>>());
    });
}

#[test]
fn a_paused_state_is_restored_as_paused_after_restart() {
    run(async {
        let h = harness(|_, _| {});
        let folder = seed(
            &h,
            CHAT,
            "Alpha",
            &run_of(CHAT, 1, 10, t0()),
            "paused",
            true,
        );
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 15, t0()));
        let worker = h.worker(CHAT, "Alpha");
        let _task = spawn_worker(&worker);
        nap(60).await;

        assert!(worker.status().paused);
        assert!(
            h.gateway.calls().is_empty(),
            "a paused chat must not talk to Telegram"
        );
        assert_eq!(state_of(&folder).expect("a state").phase, "paused");
        worker.resume();
        assert!(
            until(60, || state_of(&folder)
                .is_some_and(|state| state.last_id == 15))
            .await
        );
    });
}

#[test]
fn head_backfill_writes_the_newest_month_in_bounded_batches() {
    run(async {
        let h = harness(|_, limits| limits.head_flush_records = 250);
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 1200, t0()));
        let folder = h.folder_of(CHAT, "Alpha");
        let held = Rc::new(RefCell::new(Vec::new()));
        {
            let (folder, held) = (folder.clone(), Rc::clone(&held));
            h.gateway.observe(move |call| {
                if call.name == "history_before" {
                    held.borrow_mut().push(message_ids(&folder).len());
                }
            });
        }
        let worker = h.worker(CHAT, "Alpha");
        let _task = spawn_worker(&worker);
        assert!(
            until(300, || state_of(&folder)
                .is_some_and(|state| state.phase == "live"))
            .await
        );

        let held = held.borrow();
        assert!(
            held.iter().any(|written| (250..1200).contains(written)),
            "the month was written in batches while it was still being fetched: {held:?}"
        );
        assert!(held[..3].iter().all(|written| *written == 0));
        assert_eq!(message_ids(&folder).len(), 1200);
    });
}

#[test]
fn an_interrupted_head_backfill_resumes_from_oldest_done_id() {
    run(async {
        let h = harness(|_, limits| limits.head_flush_records = 250);
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 1200, t0()));
        h.gateway.fail("history_before", 8, Fault::Network);
        let folder = h.folder_of(CHAT, "Alpha");
        let first = h.worker(CHAT, "Alpha");
        let task = spawn_worker(&first);
        let _ = task.await;

        let interrupted = state_of(&folder).expect("a state");
        assert!(!interrupted.backfill.done);
        assert!(interrupted.backfill.oldest_done_id > 1, "{interrupted:?}");
        let resume_from = interrupted.backfill.oldest_done_id;
        let written = message_ids(&folder).len();
        assert!(written > 0 && written < 1200);

        let before = h.gateway.calls_of("history_before").len();
        let second = h.worker(CHAT, "Alpha");
        let _task = spawn_worker(&second);
        assert!(
            until(300, || state_of(&folder)
                .is_some_and(|state| state.phase == "live"))
            .await
        );
        let after = h.gateway.calls_of("history_before");
        assert_eq!(
            after[before].before,
            Some(resume_from),
            "resumed, not restarted"
        );
        assert_eq!(message_ids(&folder).len(), 1200);
    });
}

#[test]
fn an_empty_chat_marks_the_backfill_done() {
    run(async {
        let h = harness(|_, _| {});
        h.gateway.set_messages(CHAT, Vec::new());
        let folder = h.folder_of(CHAT, "Alpha");
        let worker = h.worker(CHAT, "Alpha");
        let _task = spawn_worker(&worker);
        assert!(
            until(60, || state_of(&folder)
                .is_some_and(|state| state.phase == "live"))
            .await
        );
        let state = state_of(&folder).expect("a state");
        assert!(state.backfill.done);
        assert_eq!(state.last_id, 0);
    });
}

#[test]
fn catch_up_skips_ids_at_or_below_last_id_and_floor() {
    run(async {
        let h = harness(|_, _| {});
        let folder = seed(&h, CHAT, "Alpha", &run_of(CHAT, 1, 10, t0()), "live", true);
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 20, t0()));
        h.gateway.slack_after(5);
        let worker = h.worker(CHAT, "Alpha");
        let _task = spawn_worker(&worker);
        assert!(
            until(60, || state_of(&folder)
                .is_some_and(|state| state.last_id == 20))
            .await
        );

        let ids = message_ids(&folder);
        assert_eq!(
            ids,
            (1..=20).collect::<Vec<_>>(),
            "no id written twice: {ids:?}"
        );
    });
}

#[test]
fn catch_up_pauses_between_pages() {
    run(async {
        let h = harness(|_, _| {});
        let folder = seed(&h, CHAT, "Alpha", &run_of(CHAT, 1, 10, t0()), "live", true);
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 260, t0()));
        let worker = h.worker(CHAT, "Alpha");
        let _task = spawn_worker(&worker);
        assert!(
            until(120, || state_of(&folder)
                .is_some_and(|state| state.last_id == 260))
            .await
        );

        let pages = h.gateway.calls_of("history_after");
        assert!(pages.len() >= 3, "{pages:?}");
        for pair in pages.windows(2).take(2) {
            assert!(
                pair[1].at - pair[0].at >= 1.0,
                "a page followed the last one too closely: {pages:?}"
            );
        }
        assert!(
            pages.iter().all(|call| call.limit == 100),
            "pages of a hundred"
        );
    });
}
