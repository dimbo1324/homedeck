use std::cell::RefCell;
use std::rc::Rc;

use super::fakes::*;
use crate::error::GatewayError;
use crate::events::Notifier;
use crate::halt::Halt;
use crate::supervisor::Supervisor;

/// A chat on disk with messages 1..=10, last id 10, live and complete.
fn seeded(h: &Harness) -> std::path::PathBuf {
    seed(h, CHAT, "Alpha", &run_of(CHAT, 1, 10, t0()), "live", true)
}

#[test]
fn a_flood_wait_sleeps_exactly_as_asked_and_retries_the_same_page() {
    run(async {
        let h = harness(|_, _| {});
        let folder = seeded(&h);
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 160, t0()));
        h.gateway.fail("history_after", 2, Fault::Flood(3));
        let worker = h.worker(CHAT, "Alpha");
        spawn_worker(&worker);
        assert!(
            until(120, || state_of(&folder)
                .is_some_and(|state| state.last_id == 160))
            .await
        );

        let pages = h.gateway.calls_of("history_after");
        assert_eq!(pages[2].after, pages[1].after, "the same page again");
        assert_eq!(pages[2].at - pages[1].at, 3.0);
        assert_eq!(message_ids(&folder).len(), 160);
    });
}

#[test]
fn a_flood_wait_over_ten_minutes_notifies_the_user() {
    run(async {
        let h = harness(|_, _| {});
        let folder = seeded(&h);
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 20, t0()));
        h.gateway.fail("history_after", 1, Fault::Flood(3));
        spawn_worker(&h.worker(CHAT, "Alpha"));
        assert!(
            until(60, || state_of(&folder)
                .is_some_and(|state| state.last_id == 20))
            .await
        );
        assert!(h.notifications().is_empty(), "a short wait is not news");

        let h = harness(|_, _| {});
        let folder = seeded(&h);
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 20, t0()));
        h.gateway.fail("history_after", 1, Fault::Flood(900));
        spawn_worker(&h.worker(CHAT, "Alpha"));
        assert!(
            until(1_000, || state_of(&folder)
                .is_some_and(|state| state.last_id == 20))
            .await
        );
        let notes = h.notifications();
        assert!(
            notes
                .iter()
                .any(|(title, message)| *title == "flood_wait" && message.contains("900")),
            "{notes:?}"
        );
        let pages = h.gateway.calls_of("history_after");
        assert_eq!(pages[1].at - pages[0].at, 900.0);
    });
}

#[test]
fn peer_flood_stops_backfill_instead_of_retrying() {
    run(async {
        let h = harness(|_, _| {});
        let december = run_of(CHAT, 41, 20, t0());
        let folder = seed(&h, CHAT, "Alpha", &december, "live", false);
        h.gateway.set_messages(
            CHAT,
            [run_of(CHAT, 1, 40, at("2026-11-15T12:00:00Z")), december].concat(),
        );
        h.gateway.fail("history_before", 1, Fault::PeerFlood);
        let worker = h.worker(CHAT, "Alpha");
        spawn_worker(&worker);
        nap(10).await;
        let calls = h.gateway.calls_of("history_before").len();
        nap(7_200).await;

        assert_eq!(calls, 1);
        assert_eq!(
            h.gateway.calls_of("history_before").len(),
            1,
            "no loop of retries"
        );
        assert!(h.env.account_limited.get());
        assert!(
            h.notifications()
                .iter()
                .any(|(title, _)| *title == "peer_flood")
        );
        assert!(!state_of(&folder).expect("a state").backfill.done);

        h.env.account_limited.set(false);
        worker.resume_backfill();
        assert!(
            until(300, || state_of(&folder)
                .is_some_and(|state| state.backfill.done))
            .await
        );
    });
}

#[test]
fn access_lost_moves_to_no_access_and_retries_with_backoff_up_to_an_hour() {
    run(async {
        let h = harness(|_, _| {});
        let folder = seeded(&h);
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 12, t0()));
        for nth in 1..=8 {
            h.gateway.fail("history_after", nth, Fault::AccessLost);
        }
        let worker = h.worker(CHAT, "Alpha");
        spawn_worker(&worker);
        nap(5).await;
        assert_eq!(state_of(&folder).expect("a state").phase, "no_access");
        assert_eq!(worker.status().error.as_deref(), Some("no_access"));
        assert!(
            h.notifications()
                .iter()
                .any(|(title, _)| *title == "no_access")
        );

        assert!(
            until(20_000, || state_of(&folder)
                .is_some_and(|state| state.last_id == 12))
            .await
        );
        let times: Vec<f64> = h
            .gateway
            .calls_of("history_after")
            .iter()
            .map(|call| call.at)
            .collect();
        let gaps: Vec<f64> = times
            .windows(2)
            .take(8)
            .map(|pair| pair[1] - pair[0])
            .collect();
        assert_eq!(
            gaps,
            [60.0, 120.0, 240.0, 480.0, 960.0, 1920.0, 3600.0, 3600.0]
        );
    });
}

#[test]
fn a_revoked_session_is_not_retried() {
    run(async {
        let h = harness(|_, _| {});
        seeded(&h);
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 12, t0()));
        h.gateway.fail("history_after", 1, Fault::SessionRevoked);
        let supervisor = Supervisor::new(Notifier::new(crossbeam_channel::unbounded().0));
        let worker = h.worker(CHAT, "Alpha");
        supervisor.spawn(
            "chat".to_string(),
            move |_| {
                let worker = Rc::clone(&worker);
                async move { worker.run().await }
            },
            true,
        );
        nap(3_600).await;
        assert!(supervisor.session_revoked());
        assert_eq!(
            h.gateway.calls_of("history_after").len(),
            1,
            "no hot loop after the revocation"
        );
    });
}

#[test]
fn a_vanished_folder_is_noticed_after_two_checks() {
    run(async {
        let h = harness(|_, _| {});
        let folder = seeded(&h);
        h.gateway.set_messages(CHAT, run_of(CHAT, 1, 10, t0()));
        spawn_worker(&h.worker(CHAT, "Alpha"));
        assert!(
            until(60, || state_of(&folder)
                .is_some_and(|state| state.phase == "live"))
            .await
        );
        nap(2).await;
        let started = h.gateway.calls_of("history_after")[0].at;
        std::fs::remove_dir_all(&folder).expect("the folder is deleted");

        assert!(until(900, || h.gateway.count("newest_id") > 0).await);
        let restarted = h.gateway.calls_of("newest_id")[0].at;
        let delay = restarted - started - 600.0;
        assert!(
            (19.0..=25.0).contains(&delay),
            "two checks ten seconds apart, not {delay}"
        );
        assert!(
            until(120, || message_ids(&folder).len() == 10).await,
            "the chat was fetched again"
        );
    });
}

#[test]
fn the_supervisor_restarts_with_exponential_backoff_and_resets_after_a_minute() {
    run(async {
        let supervisor = Supervisor::new(Notifier::new(crossbeam_channel::unbounded().0));
        let starts = Rc::new(RefCell::new(Vec::new()));
        let begin = tokio::time::Instant::now();
        {
            let starts = Rc::clone(&starts);
            supervisor.spawn(
                "flaky".to_string(),
                move |attempt| {
                    let starts = Rc::clone(&starts);
                    async move {
                        starts
                            .borrow_mut()
                            .push(tokio::time::Instant::now().duration_since(begin).as_secs());
                        match attempt {
                            3 => nap(70).await,
                            5 => return Ok(()),
                            _ => {}
                        }
                        Err(Halt::Gateway(GatewayError::Network))
                    }
                },
                true,
            );
        }
        nap(400).await;
        assert_eq!(*starts.borrow(), [0, 1, 3, 7, 78, 80]);
        assert_eq!(
            supervisor.errors().get("flaky"),
            None,
            "the last run ended well"
        );
    });
}

#[test]
fn a_panic_in_a_task_is_a_failure_to_restart_not_the_end() {
    run(async {
        let supervisor = Supervisor::new(Notifier::new(crossbeam_channel::unbounded().0));
        let runs = Rc::new(RefCell::new(0u32));
        {
            let runs = Rc::clone(&runs);
            supervisor.spawn(
                "fragile".to_string(),
                move |attempt| {
                    let runs = Rc::clone(&runs);
                    async move {
                        *runs.borrow_mut() += 1;
                        assert!(attempt > 0, "the library panicked");
                        Ok(())
                    }
                },
                true,
            );
        }
        nap(10).await;
        assert_eq!(*runs.borrow(), 2);
    });
}
