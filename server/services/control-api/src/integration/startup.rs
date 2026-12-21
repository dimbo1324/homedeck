use jiff::Timestamp;
use serde_json::json;
use server_common::subjects;

use super::harness::{Harness, eventually};
use crate::schedules;
use crate::state::CachedStatus;
use crate::wake;

#[tokio::test]
#[ignore = "needs Docker"]
async fn startup_provisions_every_stream_the_locks_bucket_and_the_schedules() {
    let harness = Harness::start().await;
    let js = harness.state.bus.jetstream();
    for spec in subjects::ALL_STREAMS {
        assert!(js.get_stream(spec.name).await.is_ok(), "{}", spec.name);
    }
    assert!(js.get_key_value(subjects::LOCKS_BUCKET).await.is_ok());
    let rows = schedules::all(harness.pool()).await.expect("rows");
    assert_eq!(rows.len(), harness.jobs());
    for name in ["backup", "backup_check", "secrets_check", "retention"] {
        assert!(rows.iter().any(|row| row.name == name), "{name}");
    }
    let enabled_without_next = rows
        .iter()
        .filter(|row| row.enabled && row.next().is_none())
        .count();
    assert_eq!(enabled_without_next, 0);
    let golden = rows.iter().find(|row| row.name == "golden").expect("a row");
    assert!(!golden.enabled);
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn migrating_and_seeding_again_changes_nothing_that_matters() {
    let harness = Harness::start().await;
    server_db::migrate(harness.pool())
        .await
        .expect("a second migration is a no-op");
    let before = schedules::get(harness.pool(), "topics")
        .await
        .expect("read")
        .expect("a row");
    let specs = schedules::build_specs(&harness.state.config).expect("specs");
    schedules::seed(
        harness.pool(),
        &specs,
        &harness.state.config.owner.timezone,
        &harness.state.zone,
    )
    .await
    .expect("seeded again");
    let after = schedules::get(harness.pool(), "topics")
        .await
        .expect("read")
        .expect("a row");
    assert_eq!(
        before.next(),
        after.next(),
        "an unchanged schedule keeps its due time"
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_changed_cron_moves_the_due_time_and_a_removed_job_disappears() {
    let harness = Harness::start().await;
    sqlx::query("INSERT INTO schedules (name, cron, tz, misfire) VALUES ('stale', '0 0 * * * *', 'UTC', 'skip')")
        .execute(harness.pool())
        .await
        .expect("a stale row");
    let mut config = harness.state.config.clone();
    config.schedules = vec![server_common::config::ScheduleOverride {
        name: "topics".into(),
        cron: Some("0 30 4 * * *".into()),
        enabled: None,
    }];
    let specs = schedules::build_specs(&config).expect("specs");
    schedules::seed(
        harness.pool(),
        &specs,
        &config.owner.timezone,
        &harness.state.zone,
    )
    .await
    .expect("seeded");
    let topics = schedules::get(harness.pool(), "topics")
        .await
        .expect("read")
        .expect("a row");
    assert_eq!(topics.cron, "0 30 4 * * *");
    let local = topics
        .next()
        .expect("a due time")
        .to_zoned(harness.state.zone.clone());
    assert_eq!((local.hour(), local.minute()), (4, 30));
    assert!(
        schedules::get(harness.pool(), "stale")
            .await
            .expect("read")
            .is_none()
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_wake_up_applies_each_misfire_policy_records_the_gap_and_tells_the_owner() {
    let harness = Harness::start().await;
    sqlx::query("UPDATE schedules SET cron = '0 0 * * * *' WHERE name IN ('topics', 'reconcile')")
        .execute(harness.pool())
        .await
        .expect("hourly");
    let far = "2100-01-01T00:00:00Z".parse().expect("an instant");
    *harness.state.collector.write().await = Some(CachedStatus {
        status: serde_json::from_value(json!({
            "at": "2100-01-01T00:00:00Z", "run_state": "running", "library": [], "library_synced": true,
            "chats": [{
                "chat_id": 1, "title": "t", "phase": "catch_up", "last_id": 0, "records": 0,
                "newest_date": null, "oldest_date": null, "paused": false, "error": null,
                "last_contact_at": null, "last_recheck_at": null, "backfill_kind": "",
                "backfill_progress": null, "possible_loss_since": null
            }],
            "disk": null, "flood_waits": [], "warnings": []
        }))
        .expect("a status"),
        seen_at: far,
    });
    let down_since = Timestamp::now()
        .checked_sub(jiff::SignedDuration::from_hours(5))
        .expect("an instant");
    wake::handle(&harness.state, down_since).await;

    let (downtime_s,): (i64,) =
        sqlx::query_as("SELECT downtime_s FROM wake_events ORDER BY id DESC LIMIT 1")
            .fetch_one(harness.pool())
            .await
            .expect("a wake event");
    assert!((5 * 3600 - 30..=5 * 3600 + 30).contains(&downtime_s));

    let alert = harness
        .last_event("ALERT", "evt.alert.info")
        .await
        .expect("an alert");
    assert_eq!(alert["payload"]["code"], "wake");
    let message = alert["payload"]["message"].as_str().expect("a message");
    assert!(
        message.starts_with("Сервер проснулся после 5 ч"),
        "{message}"
    );
    assert!(message.contains("догоняю 1 чат"));

    eventually(|| async { harness.last_event("JOBS", subjects::JOB_TOPICS).await }).await;
    assert!(
        harness
            .last_event("JOBS", subjects::JOB_RECONCILE)
            .await
            .is_none(),
        "skip never runs"
    );
    let reconcile = schedules::get(harness.pool(), "reconcile")
        .await
        .expect("read")
        .expect("a row");
    assert!(reconcile.next().expect("moved on") > Timestamp::now());
    assert!(
        reconcile
            .last_result
            .as_deref()
            .is_some_and(|text| text.contains("skipped"))
    );
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn a_wake_up_with_a_silent_collector_says_so() {
    let harness = Harness::start().await;
    harness.state.quiet_for(0);
    let down_since = Timestamp::now()
        .checked_sub(jiff::SignedDuration::from_mins(10))
        .expect("an instant");
    let state = harness.state.clone();
    let handle = tokio::spawn(async move { wake::handle(&state, down_since).await });
    tokio::time::timeout(std::time::Duration::from_secs(90), handle)
        .await
        .expect("the wake-up ends within its wait")
        .expect("no panic");
    let alert = harness
        .last_event("ALERT", "evt.alert.info")
        .await
        .expect("an alert");
    assert!(
        alert["payload"]["message"]
            .as_str()
            .expect("a message")
            .contains("сборщик пока не отвечает")
    );
    assert!(
        harness.state.is_quiet(),
        "the service monitor is muted after a wake-up"
    );
}
