use jiff::Timestamp;
use server_common::subjects;

use super::{PERIOD_SUBJECTS, scheduled_event_id};

#[test]
fn a_scheduled_event_id_is_stable_for_one_job_and_one_scheduled_time() {
    let at: Timestamp = "2026-12-20T13:00:00Z".parse().expect("an instant");
    assert_eq!(
        scheduled_event_id("topics", at),
        scheduled_event_id("topics", at)
    );
    assert_eq!(scheduled_event_id("topics", at), "sched:topics:1797771600");
}

#[test]
fn different_jobs_or_times_never_share_an_id() {
    let a: Timestamp = "2026-12-20T13:00:00Z".parse().expect("an instant");
    let b: Timestamp = "2026-12-20T14:00:00Z".parse().expect("an instant");
    assert_ne!(
        scheduled_event_id("topics", a),
        scheduled_event_id("topics", b)
    );
    assert_ne!(
        scheduled_event_id("topics", a),
        scheduled_event_id("hot", a)
    );
}

#[test]
fn a_catch_up_of_a_missed_hour_has_the_id_of_that_hour() {
    let missed: Timestamp = "2026-12-20T09:00:00Z".parse().expect("an instant");
    assert!(scheduled_event_id("rollups", missed).ends_with(&missed.as_second().to_string()));
}

#[test]
fn only_the_period_subjects_may_be_published_from_a_schedule_row() {
    assert_eq!(PERIOD_SUBJECTS.len(), 5);
    for subject in [
        subjects::JOB_RECONCILE,
        subjects::JOB_ROLLUPS,
        subjects::JOB_HOT,
        subjects::JOB_TOPICS,
        subjects::JOB_GOLDEN,
    ] {
        assert!(PERIOD_SUBJECTS.contains(&subject));
    }
    for subject in [
        subjects::JOB_DIGEST_BUILD,
        subjects::JOB_REINDEX,
        "ctl.collector.trim",
        "evt.alert.info",
    ] {
        assert!(!PERIOD_SUBJECTS.contains(&subject), "{subject}");
    }
}
