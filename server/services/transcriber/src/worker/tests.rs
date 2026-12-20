use jiff::Timestamp;

use super::*;

fn at(rfc3339: &str) -> Timestamp {
    rfc3339.parse().unwrap()
}

fn config(window: &str) -> ServerConfig {
    let mut config = ServerConfig::default();
    config.gpu.night_window = window.to_string();
    config
}

// The default zone is America/Montevideo, UTC-3 all year.
#[test]
fn the_night_window_is_read_in_the_owners_zone() {
    let config = config("01:00-07:00");
    assert!(
        in_window_at(at("2026-12-20T04:00:00Z"), &config),
        "01:00 local"
    );
    assert!(
        in_window_at(at("2026-12-20T09:59:59Z"), &config),
        "06:59 local"
    );
    assert!(
        !in_window_at(at("2026-12-20T10:00:00Z"), &config),
        "07:00 local ends it"
    );
    assert!(
        !in_window_at(at("2026-12-20T03:59:59Z"), &config),
        "00:59 local"
    );
    assert!(
        !in_window_at(at("2026-12-20T18:00:00Z"), &config),
        "15:00 local"
    );
}

#[test]
fn a_window_that_wraps_midnight_covers_both_sides() {
    let config = config("22:00-06:00");
    assert!(
        in_window_at(at("2026-12-21T01:00:00Z"), &config),
        "22:00 local"
    );
    assert!(
        in_window_at(at("2026-12-20T05:00:00Z"), &config),
        "02:00 local"
    );
    assert!(
        !in_window_at(at("2026-12-20T09:00:00Z"), &config),
        "06:00 local"
    );
    assert!(
        !in_window_at(at("2026-12-20T15:00:00Z"), &config),
        "12:00 local"
    );
}

#[test]
fn a_malformed_window_is_never_the_night() {
    assert!(!in_window_at(at("2026-12-20T05:00:00Z"), &config("night")));
}

#[test]
fn a_long_recording_by_day_waits_and_by_night_runs() {
    assert!(should_defer(Some(21.0 * 60.0), 20, false));
    assert!(!should_defer(Some(21.0 * 60.0), 20, true));
    assert!(
        !should_defer(Some(20.0 * 60.0), 20, false),
        "exactly the limit still runs"
    );
    assert!(!should_defer(Some(5.0), 20, false));
}

#[test]
fn a_recording_of_unknown_length_is_treated_as_short() {
    assert!(!should_defer(None, 20, false));
    assert!(!should_defer(Some(f64::NAN), 20, false));
}

#[test]
fn a_zero_limit_defers_everything_by_day() {
    assert!(should_defer(Some(1.0), 0, false));
}

#[test]
fn an_engine_failure_is_retried_twice_and_final_on_the_third_delivery() {
    assert!(!engine_failure_is_final(1));
    assert!(!engine_failure_is_final(2));
    assert!(engine_failure_is_final(3));
    assert!(engine_failure_is_final(5));
    assert!(engine_failure_is_final(i64::MAX), "the night loop's marker");
}

proptest::proptest! {
    #[test]
    fn deferral_is_monotonic_in_the_length(a in 0.0f64..100_000.0, b in 0.0f64..100_000.0, limit in 0u32..600) {
        let (short, long) = if a <= b { (a, b) } else { (b, a) };
        if should_defer(Some(short), limit, false) {
            proptest::prop_assert!(should_defer(Some(long), limit, false));
        }
    }

    #[test]
    fn nothing_is_deferred_at_night(seconds in 0.0f64..1.0e7, limit in 0u32..600) {
        proptest::prop_assert!(!should_defer(Some(seconds), limit, true));
    }
}

mod logging {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    use serde_json::Value;
    use server_common::events::{MediaJob, MediaType};
    use server_common::logging::{JsonLayer, Sink, note};
    use tracing_subscriber::EnvFilter;
    use tracing_subscriber::layer::SubscriberExt;

    use crate::worker::{Done, JobError, observed};

    #[derive(Default)]
    struct Buffer(Mutex<Vec<u8>>);

    impl Sink for Buffer {
        fn line(&self, line: &[u8]) {
            self.0.lock().unwrap().extend_from_slice(line);
        }
    }

    fn job() -> MediaJob {
        MediaJob {
            chat_id: -1001234567890,
            msg_id: 77,
            date: "2026-12-20T10:00:00Z".parse().unwrap(),
            media_type: MediaType::parse("voice"),
            file_path: "Secret Chat Name/media/voice.ogg".to_string(),
            sha256: "ab12".repeat(16),
            mime: None,
            size: None,
            duration_s: None,
            grouped_id: None,
            lang_hint: None,
            candidate: false,
        }
    }

    fn capture(night: bool, result: Result<Done, JobError>) -> Vec<Value> {
        let buffer = Arc::new(Buffer::default());
        let layer = JsonLayer::new(
            "transcriber",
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
            let _ = runtime.block_on(observed(&job(), night, async {
                note("model", "base");
                note("chars", 120);
                result
            }));
        });
        let bytes = buffer.0.lock().unwrap().clone();
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    const ALLOWED: [&str; 14] = [
        "ts",
        "level",
        "service",
        "target",
        "msg",
        "process",
        "chat_id",
        "msg_id",
        "sha256",
        "night",
        "outcome",
        "elapsed_ms",
        "model",
        "chars",
    ];

    #[test]
    fn a_transcribed_recording_ends_ok_with_its_ids_model_and_size() {
        let lines = capture(false, Ok(Done::Transcribed));
        assert_eq!(lines.len(), 1);
        let line = lines[0].as_object().unwrap();
        assert_eq!(line["process"], "transcriber.job");
        assert_eq!(line["outcome"], "ok");
        assert_eq!(line["chat_id"], -1001234567890_i64);
        assert_eq!(line["msg_id"], 77);
        assert_eq!(line["sha256"], "ab12".repeat(16));
        assert_eq!(line["model"], "base");
        assert_eq!(line["chars"], 120);
        for key in line.keys() {
            assert!(ALLOWED.contains(&key.as_str()), "unexpected field {key}");
        }
        assert!(
            !serde_json::to_string(&lines)
                .unwrap()
                .contains("Secret Chat Name")
        );
    }

    #[test]
    fn a_deferred_recording_is_skipped_and_says_it_was_deferred() {
        let lines = capture(false, Ok(Done::Deferred));
        assert_eq!(lines[0]["outcome"], "skipped");
        assert_eq!(lines[0]["deferred"], true);
    }

    #[test]
    fn a_reused_transcript_is_marked_and_a_failure_names_its_reason() {
        assert_eq!(capture(true, Ok(Done::Reused))[0]["reused"], true);
        let lines = capture(
            true,
            Err(JobError::Fatal("the model file is missing".into())),
        );
        assert_eq!(lines[0]["outcome"], "failed");
        assert_eq!(lines[0]["error"], "the model file is missing");
        assert_eq!(lines[0]["night"], true);
    }
}
