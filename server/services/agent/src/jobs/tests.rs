use super::*;

#[test]
fn the_consumer_listens_to_the_two_digest_jobs_on_the_jobs_stream() {
    let spec = spec();
    assert_eq!(spec.stream, "JOBS");
    assert_eq!(spec.durable, "agent-jobs");
    assert_eq!(
        spec.filter_subjects,
        ["job.digest.build", "job.digest.rewrite"]
    );
    assert_eq!(spec.ack_wait, Duration::from_secs(15 * 60));
    assert_eq!(spec.concurrency, 1);
}

#[test]
fn a_transient_failure_is_retried_and_a_permanent_one_is_not() {
    for transient in [
        DigestError::Llm("down".into()),
        DigestError::Bus("down".into()),
        DigestError::Privacy("lookup".into()),
        DigestError::Database(sqlx::Error::PoolTimedOut),
    ] {
        assert!(matches!(classify(transient), HandlerError::Retry(_)));
    }
    for permanent in [
        DigestError::NotFound(1),
        DigestError::Invalid("x".into()),
        DigestError::NothingToReport,
        DigestError::Corrupt("x".into()),
    ] {
        assert!(matches!(classify(permanent), HandlerError::Fatal(_)));
    }
}

#[test]
fn the_failure_reason_is_kept_for_the_failed_jobs_table() {
    assert!(
        matches!(classify(DigestError::NothingToReport), HandlerError::Fatal(reason) if reason.contains("nothing to report"))
    );
}
