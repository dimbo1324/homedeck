use std::time::Duration;

use super::*;

#[test]
fn the_retry_pause_grows_and_then_stays_at_the_last_step() {
    assert_eq!(backoff_for(1), Duration::from_secs(10));
    assert_eq!(backoff_for(2), Duration::from_secs(60));
    assert_eq!(backoff_for(3), Duration::from_secs(300));
    assert_eq!(backoff_for(4), Duration::from_secs(1800));
    assert_eq!(backoff_for(5), Duration::from_secs(1800));
    assert_eq!(backoff_for(99), Duration::from_secs(1800));
}

#[test]
fn a_nonsense_attempt_number_uses_the_first_pause() {
    assert_eq!(backoff_for(0), Duration::from_secs(10));
    assert_eq!(backoff_for(-4), Duration::from_secs(10));
}

#[test]
fn a_handler_error_keeps_its_kind_and_reason() {
    assert!(
        matches!(HandlerError::retry("later"), HandlerError::Retry(reason) if reason == "later")
    );
    assert!(matches!(HandlerError::fatal(42), HandlerError::Fatal(reason) if reason == "42"));
}

#[test]
fn a_consumer_spec_has_sane_defaults_and_at_least_one_worker() {
    let spec = ConsumerSpec::new(
        "JOBS",
        "agent-jobs",
        &["job.digest.build", "job.digest.rewrite"],
    );
    assert_eq!(spec.stream, "JOBS");
    assert_eq!(spec.durable, "agent-jobs");
    assert_eq!(
        spec.filter_subjects,
        ["job.digest.build", "job.digest.rewrite"]
    );
    assert_eq!(spec.concurrency, 1);
    assert_eq!(spec.ack_wait, subjects::ACK_WAIT);
    let tuned = spec
        .clone()
        .concurrency(0)
        .ack_wait(Duration::from_secs(900));
    assert_eq!(tuned.concurrency, 1);
    assert_eq!(tuned.ack_wait, Duration::from_secs(900));
    assert_eq!(spec.clone().concurrency(4).concurrency, 4);
}
