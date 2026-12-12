use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use super::fakes::*;
use crate::slots::BackfillSlots;

#[test]
fn only_one_chat_downloads_history_at_a_time() {
    run(async {
        let h = harness(|_, _| {});
        let other = -1_002_000_000_001;
        for chat in [CHAT, other] {
            let december = run_of(chat, 41, 20, t0());
            seed(&h, chat, &format!("Chat {chat}"), &december, "live", false);
            h.gateway.set_messages(
                chat,
                [run_of(chat, 1, 20, at("2026-11-15T12:00:00Z")), december].concat(),
            );
        }
        let busiest = Rc::new(RefCell::new(0usize));
        {
            let (slots, busiest) = (Rc::clone(&h.env.slots), Rc::clone(&busiest));
            h.gateway.observe(move |call| {
                if call.name == "history_before" {
                    let mut busiest = busiest.borrow_mut();
                    *busiest = (*busiest).max(slots.holders().len());
                }
            });
        }
        let workers = [
            h.worker(CHAT, &format!("Chat {CHAT}")),
            h.worker(other, &format!("Chat {other}")),
        ];
        workers.iter().for_each(|worker| {
            spawn_worker(worker);
        });
        let folders = [
            h.folder_of(CHAT, &format!("Chat {CHAT}")),
            h.folder_of(other, &format!("Chat {other}")),
        ];
        assert!(
            until(600, || folders.iter().all(
                |folder| state_of(folder).is_some_and(|state| state.backfill.done)
            ))
            .await
        );
        assert_eq!(*busiest.borrow(), 1);
    });
}

#[test]
fn slots_are_granted_in_arrival_order() {
    run(async {
        let slots = BackfillSlots::new(1);
        let order = Rc::new(RefCell::new(Vec::new()));
        let first = slots.acquire(1).await;
        for chat in [2, 3, 4] {
            let (slots, order) = (Rc::clone(&slots), Rc::clone(&order));
            tokio::task::spawn_local(async move {
                let _guard = slots.acquire(chat).await;
                order.borrow_mut().push(chat);
                nap(1).await;
            });
            nap(1).await;
        }
        assert_eq!(slots.waiting(), vec![2, 3, 4]);
        drop(first);
        nap(10).await;
        assert_eq!(*order.borrow(), vec![2, 3, 4]);
        assert!(slots.holders().is_empty());
    });
}

#[test]
fn a_holder_may_reenter_without_waiting() {
    run(async {
        let slots = BackfillSlots::new(1);
        let outer = slots.acquire(1).await;
        let inner = tokio::time::timeout(Duration::ZERO, slots.acquire(1)).await;
        assert!(inner.is_ok(), "the holder waited for itself");
        drop(inner);
        assert_eq!(slots.holders(), vec![1], "the outer claim is still held");
        drop(outer);
        assert!(slots.holders().is_empty());
        let stranger = slots.acquire(2).await;
        let blocked = tokio::time::timeout(Duration::from_secs(1), slots.acquire(1)).await;
        assert!(blocked.is_err(), "another chat does wait");
        drop(stranger);
    });
}

#[test]
fn a_waiter_that_gives_up_does_not_keep_the_slot() {
    run(async {
        let slots = BackfillSlots::new(1);
        let holder = slots.acquire(1).await;
        let abandoned = tokio::time::timeout(Duration::from_secs(1), slots.acquire(2)).await;
        assert!(abandoned.is_err());
        drop(holder);
        let next = tokio::time::timeout(Duration::from_secs(1), slots.acquire(3)).await;
        assert!(next.is_ok(), "the slot went to nobody");
    });
}

#[test]
fn the_pause_between_chats_applies_after_the_slot_is_released() {
    run(async {
        let h = harness(|_, _| {});
        let other = -1_002_000_000_001;
        let mut folders = Vec::new();
        for chat in [CHAT, other] {
            let december = run_of(chat, 41, 20, t0());
            folders.push(seed(
                &h,
                chat,
                &format!("Chat {chat}"),
                &december,
                "live",
                false,
            ));
            h.gateway.set_messages(
                chat,
                [run_of(chat, 1, 20, at("2026-11-15T12:00:00Z")), december].concat(),
            );
        }
        let first = h.worker(CHAT, &format!("Chat {CHAT}"));
        spawn_worker(&first);
        nap(1).await;
        let second = h.worker(other, &format!("Chat {other}"));
        spawn_worker(&second);
        assert!(
            until(600, || folders.iter().all(
                |folder| state_of(folder).is_some_and(|state| state.backfill.done)
            ))
            .await
        );

        let calls = h.gateway.calls_of("history_before");
        let last_of_first = calls
            .iter()
            .filter(|call| call.chat_id == CHAT)
            .map(|call| call.at)
            .fold(0.0, f64::max);
        let first_of_second = calls
            .iter()
            .filter(|call| call.chat_id == other)
            .map(|call| call.at)
            .fold(f64::MAX, f64::min);
        assert!(
            first_of_second - last_of_first < 5.0,
            "the second chat had to wait out the first one's pause: {first_of_second} after {last_of_first}"
        );
    });
}
