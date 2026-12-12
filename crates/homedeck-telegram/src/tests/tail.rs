use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::fakes::*;

const OCTOBER: &str = "2026-10-15T12:00:00Z";
const NOVEMBER: &str = "2026-11-15T12:00:00Z";

/// Messages 1..=20 in October, 21..=40 in November, 41..=60 in December.
fn three_months() -> Vec<homedeck_chats::MessageRecord> {
    let mut all = run_of(CHAT, 1, 20, at(OCTOBER));
    all.extend(run_of(CHAT, 21, 20, at(NOVEMBER)));
    all.extend(run_of(CHAT, 41, 20, t0()));
    all
}

/// December on disk and the tail still to do, as a head backfill leaves a chat.
fn after_head(h: &Harness) -> std::path::PathBuf {
    let december: Vec<_> = three_months()
        .into_iter()
        .filter(|record| record.msg_id > 40)
        .collect();
    let folder = seed(h, CHAT, "Alpha", &december, "live", false);
    h.gateway.set_messages(CHAT, three_months());
    folder
}

#[test]
fn tail_walks_months_newest_first_down_to_the_floor() {
    run(async {
        let h = harness(|_, _| {});
        let folder = after_head(&h);
        set_floor(&folder, 5);
        let worker = h.worker(CHAT, "Alpha");
        spawn_worker(&worker);
        assert!(
            until(300, || state_of(&folder)
                .is_some_and(|state| state.backfill.done))
            .await
        );

        assert_eq!(message_ids(&folder), (6..=60).collect::<Vec<_>>());
        let state = state_of(&folder).expect("a state");
        assert!(state.chunks.keys().any(|key| key.starts_with("2026-11")));
        assert!(state.chunks.keys().any(|key| key.starts_with("2026-10")));
        let offsets: Vec<Option<i64>> = h
            .gateway
            .calls_of("history_before")
            .iter()
            .map(|call| call.before)
            .collect();
        assert_eq!(
            offsets[0],
            Some(41),
            "the walk starts below what the head wrote: {offsets:?}"
        );
        assert!(
            offsets.windows(2).all(|pair| pair[1] < pair[0]),
            "{offsets:?}"
        );
    });
}

#[test]
fn tail_releases_its_slot_while_paused() {
    run(async {
        let h = harness(|_, _| {});
        let folder = after_head(&h);
        let worker = h.worker(CHAT, "Alpha");
        spawn_worker(&worker);
        assert!(until(30, || !h.gateway.calls_of("history_before").is_empty()).await);
        worker.pause_backfill();
        nap(30).await;
        let calls = h.gateway.calls_of("history_before").len();
        assert!(
            h.env.slots.holders().is_empty(),
            "a paused download holds no slot"
        );
        nap(60).await;
        assert_eq!(
            h.gateway.calls_of("history_before").len(),
            calls,
            "and asks for nothing"
        );
        assert!(!state_of(&folder).expect("a state").backfill.done);

        worker.resume_backfill();
        assert!(
            until(300, || state_of(&folder)
                .is_some_and(|state| state.backfill.done))
            .await
        );
        assert_eq!(message_ids(&folder).len(), 60);
    });
}

#[test]
fn a_floor_raised_during_the_walk_is_respected() {
    run(async {
        let h = harness(|_, _| {});
        let november = run_of(CHAT, 21, 20, at(NOVEMBER));
        let december = run_of(CHAT, 41, 20, t0());
        let folder = seed(&h, CHAT, "Alpha", &december, "live", false);
        h.gateway.set_messages(CHAT, [november, december].concat());
        let raised = Rc::new(Cell::new(false));
        {
            let (folder, raised) = (folder.clone(), Rc::clone(&raised));
            h.gateway.observe(move |call| {
                if call.name == "history_before"
                    && call.before.is_some_and(|before| before < 41)
                    && !raised.get()
                {
                    raised.set(true);
                    set_floor(&folder, 30);
                }
            });
        }
        let worker = h.worker(CHAT, "Alpha");
        spawn_worker(&worker);
        assert!(
            until(300, || state_of(&folder)
                .is_some_and(|state| state.backfill.done))
            .await
        );
        assert!(raised.get());
        assert_eq!(message_ids(&folder), (31..=60).collect::<Vec<_>>());
        assert_eq!(state_of(&folder).expect("a state").floor_id, 30);
    });
}

#[test]
fn a_floor_lowered_during_the_walk_triggers_another_pass() {
    run(async {
        let h = harness(|_, _| {});
        let folder = after_head(&h);
        set_floor(&folder, 30);
        let lowered = Rc::new(Cell::new(false));
        {
            let (folder, lowered) = (folder.clone(), Rc::clone(&lowered));
            h.gateway.observe(move |call| {
                if call.name == "history_before"
                    && call.before.is_some_and(|before| before < 41)
                    && !lowered.get()
                {
                    lowered.set(true);
                    set_floor(&folder, 10);
                }
            });
        }
        let worker = h.worker(CHAT, "Alpha");
        spawn_worker(&worker);
        assert!(
            until(600, || state_of(&folder)
                .is_some_and(|state| state.backfill.done))
            .await
        );
        assert!(lowered.get());
        assert_eq!(
            message_ids(&folder),
            (11..=60).collect::<Vec<_>>(),
            "the second pass reached the new floor"
        );
    });
}

#[test]
fn tail_flushes_every_twenty_thousand_records() {
    run(async {
        let h = harness(|_, limits| limits.tail_flush_records = 50);
        let november = run_of(CHAT, 1, 220, at(NOVEMBER));
        let december = run_of(CHAT, 1000, 20, t0());
        let folder = seed(&h, CHAT, "Alpha", &december, "live", false);
        h.gateway.set_messages(CHAT, [november, december].concat());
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
        spawn_worker(&worker);
        assert!(
            until(600, || state_of(&folder)
                .is_some_and(|state| state.backfill.done))
            .await
        );
        assert_eq!(message_ids(&folder).len(), 240);
        assert!(
            held.borrow()
                .iter()
                .any(|written| (70..240).contains(written)),
            "the month was written in pieces while the walk went on: {:?}",
            held.borrow()
        );
    });
}
