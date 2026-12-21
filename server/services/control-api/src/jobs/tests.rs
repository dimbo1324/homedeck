use jiff::Timestamp;
use server_common::subjects;

use super::{JobError, PERIOD_SUBJECTS, observed, scheduled_event_id};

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

mod logging {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    use serde_json::Value;
    use server_common::logging::{JsonLayer, Sink, note, trace_id};
    use tracing_subscriber::EnvFilter;
    use tracing_subscriber::layer::SubscriberExt;

    use super::{JobError, observed};

    #[derive(Default)]
    struct Buffer(Mutex<Vec<u8>>);

    impl Sink for Buffer {
        fn line(&self, line: &[u8]) {
            self.0.lock().unwrap().extend_from_slice(line);
        }
    }

    fn capture(work: Result<String, JobError>) -> Vec<Value> {
        let buffer = Arc::new(Buffer::default());
        let layer = JsonLayer::new(
            "control-api",
            buffer.clone(),
            Arc::new(AtomicBool::new(false)),
        );
        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("info"))
            .with(layer);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        tracing::subscriber::with_default(subscriber, || {
            let _ = runtime.block_on(trace_id::scope(
                "01TRACEOFTHEJOB".to_string(),
                observed("reconcile", "scheduler", async {
                    note("kind", "period");
                    note("subject", "job.reconcile");
                    work
                }),
            ));
        });
        let bytes = buffer.0.lock().unwrap().clone();
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    const ALLOWED: [&str; 13] = [
        "ts",
        "level",
        "service",
        "target",
        "msg",
        "trace",
        "process",
        "job",
        "requested_by",
        "outcome",
        "elapsed_ms",
        "kind",
        "subject",
    ];

    #[test]
    fn a_published_job_ends_in_one_info_line_under_its_trace() {
        let lines = capture(Ok("published job.reconcile".to_string()));
        assert_eq!(lines.len(), 1);
        let line = lines[0].as_object().unwrap();
        assert_eq!(line["process"], "control.job");
        assert_eq!(line["level"], "info");
        assert_eq!(line["outcome"], "ok");
        assert_eq!(line["job"], "reconcile");
        assert_eq!(line["requested_by"], "scheduler");
        assert_eq!(line["kind"], "period");
        assert_eq!(line["subject"], "job.reconcile");
        assert_eq!(line["trace"], "01TRACEOFTHEJOB");
        for key in line.keys() {
            assert!(ALLOWED.contains(&key.as_str()), "unexpected field {key}");
        }
        assert!(!line.values().any(|value| value == "<redacted>"));
    }

    #[test]
    fn a_job_that_cannot_run_is_failed_and_says_why() {
        let lines = capture(Err(JobError::Config(
            "job `reconcile` names no known subject".to_string(),
        )));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["outcome"], "failed");
        assert_eq!(lines[0]["error"], "job `reconcile` names no known subject");
    }
}
