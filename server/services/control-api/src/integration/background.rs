use jiff::Timestamp;
use serde_json::json;
use server_common::events::Heartbeat;
use server_common::subjects;

use super::harness::{Harness, eventually};
use crate::{collector, monitor, scheduler};

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_heartbeat_over_the_bus_is_recorded_and_a_mismatched_one_is_not() {
    let harness = Harness::start().await;
    tokio::spawn(monitor::run_relay(harness.state.clone()));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let beat = |service: &str| Heartbeat {
        service: service.into(),
        at: Timestamp::now(),
        version: "1".into(),
    };
    harness
        .state
        .bus
        .publish_core(&subjects::heartbeat("linker"), &beat("linker"))
        .await
        .expect("published");
    harness
        .state
        .bus
        .publish_core(&subjects::heartbeat("linker"), &beat("bot"))
        .await
        .expect("published");
    eventually(|| async {
        let rows = server_db::heartbeat::all(harness.pool())
            .await
            .expect("rows");
        rows.iter().find(|row| row.service == "linker").map(|_| ())
    })
    .await;
    let rows = server_db::heartbeat::all(harness.pool())
        .await
        .expect("rows");
    assert!(
        rows.iter().all(|row| row.service != "bot"),
        "a service may only report itself"
    );
    harness.state.cancel.cancel();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_silent_service_raises_one_alert_and_a_returning_one_raises_another() {
    let harness = Harness::start().await;
    server_db::heartbeat::record(
        harness.pool(),
        "bot",
        Timestamp::now()
            .checked_sub(jiff::SignedDuration::from_mins(10))
            .expect("an instant"),
        "1",
    )
    .await
    .expect("a heartbeat");
    monitor::check(&harness.state).await;
    monitor::check(&harness.state).await;
    assert_eq!(
        harness.count_events("ALERT", "evt.alert.warning").await,
        1,
        "one alert, not one per minute"
    );
    let alert = harness
        .last_event("ALERT", "evt.alert.warning")
        .await
        .expect("an alert");
    assert_eq!(alert["payload"]["code"], "service_down");
    assert_eq!(alert["payload"]["details"]["service"], "bot");

    server_db::heartbeat::record(harness.pool(), "bot", Timestamp::now(), "1")
        .await
        .expect("a heartbeat");
    monitor::check(&harness.state).await;
    let back = harness
        .last_event("ALERT", "evt.alert.info")
        .await
        .expect("an alert");
    assert_eq!(back["payload"]["code"], "service_up");
    monitor::check(&harness.state).await;
    assert_eq!(harness.count_events("ALERT", "evt.alert.info").await, 1);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_monitor_stays_quiet_while_the_system_wakes_up_and_ignores_itself() {
    let harness = Harness::start().await;
    let old = Timestamp::now()
        .checked_sub(jiff::SignedDuration::from_mins(30))
        .expect("an instant");
    server_db::heartbeat::record(harness.pool(), "bot", old, "1")
        .await
        .expect("a heartbeat");
    server_db::heartbeat::record(harness.pool(), "control-api", old, "1")
        .await
        .expect("a heartbeat");
    harness.state.quiet_for(300);
    monitor::check(&harness.state).await;
    assert_eq!(harness.count_events("ALERT", "evt.alert.warning").await, 0);
    harness
        .state
        .quiet_until
        .store(0, std::sync::atomic::Ordering::Relaxed);
    monitor::check(&harness.state).await;
    assert_eq!(
        harness.count_events("ALERT", "evt.alert.warning").await,
        1,
        "only the bot; never this service"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn the_status_listener_caches_the_collector_and_resolves_the_library() {
    let harness = Harness::start().await;
    harness
        .post("/v1/chats", Some(json!({ "reference": "@uy_bancos" })))
        .await;
    tokio::spawn(collector::run_status_listener(harness.state.clone()));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let status = json!({
        "at": "2026-12-20T10:00:00Z", "run_state": "running", "chats": [], "disk": null, "flood_waits": [],
        "warnings": [], "library_synced": true,
        "library": [{ "reference": "@uy_bancos", "status": "found", "chat_id": -321 }]
    });
    harness
        .state
        .bus
        .client()
        .publish(
            subjects::COLLECTOR_STATUS,
            serde_json::to_vec(&status).expect("json").into(),
        )
        .await
        .expect("published");
    let cached = eventually(|| async { collector::snapshot(&harness.state).await }).await;
    assert_eq!(cached.status.run_state, "running");
    let chat_id = eventually(|| async {
        let (id,): (Option<i64>,) = sqlx::query_as("SELECT chat_id FROM library_entries LIMIT 1")
            .fetch_one(harness.pool())
            .await
            .expect("a row");
        id
    })
    .await;
    assert_eq!(chat_id, -321);
    let (_, report) = harness.get("/v1/status").await;
    assert_eq!(report["collector"]["run_state"], "running");
    harness.state.cancel.cancel();
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_due_job_is_claimed_once_published_once_and_moved_on() {
    let harness = Harness::start().await;
    sqlx::query(
        "UPDATE schedules SET next_run_at = now() - interval '1 minute' WHERE name = 'topics'",
    )
    .execute(harness.pool())
    .await
    .expect("due");
    scheduler::run_due(&harness.state, Timestamp::now()).await;
    scheduler::run_due(&harness.state, Timestamp::now()).await;
    eventually(|| async { harness.last_event("JOBS", subjects::JOB_TOPICS).await }).await;
    assert_eq!(harness.count_events("JOBS", subjects::JOB_TOPICS).await, 1);
    let row = crate::schedules::get(harness.pool(), "topics")
        .await
        .expect("read")
        .expect("a row");
    assert!(row.next().expect("a next run") > Timestamp::now());
    let finished = eventually(|| async {
        crate::schedules::get(harness.pool(), "topics")
            .await
            .ok()
            .flatten()
            .filter(|row| row.last().is_some())
    })
    .await;
    assert_eq!(
        finished.last_result.as_deref(),
        Some("published job.topics")
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_digest_schedule_without_a_target_fails_with_a_clear_result() {
    let harness = Harness::start().await;
    sqlx::query("UPDATE schedules SET next_run_at = now() - interval '1 minute' WHERE name = 'digest.weekly'")
        .execute(harness.pool())
        .await
        .expect("due");
    scheduler::run_due(&harness.state, Timestamp::now()).await;
    let row = eventually(|| async {
        crate::schedules::get(harness.pool(), "digest.weekly")
            .await
            .ok()
            .flatten()
            .filter(|row| row.last().is_some())
    })
    .await;
    assert!(
        row.last_result
            .as_deref()
            .is_some_and(|text| text.contains("no digest target"))
    );
    assert!(
        harness
            .last_event("JOBS", subjects::JOB_DIGEST_BUILD)
            .await
            .is_none()
    );
}
