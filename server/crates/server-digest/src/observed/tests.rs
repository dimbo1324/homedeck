use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use server_common::logging::{JsonLayer, Sink, note};
use server_common::process;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;

use super::*;

const TITLE: &str = "Ипотека Марии Гонзалес";

#[derive(Default)]
struct Buffer(Mutex<Vec<u8>>);

impl Sink for Buffer {
    fn line(&self, line: &[u8]) {
        self.0.lock().unwrap().extend_from_slice(line);
    }
}

fn capture(result: Result<i64>) -> (Vec<Value>, String) {
    let buffer = Arc::new(Buffer::default());
    let layer = JsonLayer::new("agent", buffer.clone(), Arc::new(AtomicBool::new(false)));
    let subscriber = tracing_subscriber::registry()
        .with(EnvFilter::new("info"))
        .with(layer);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    tracing::subscriber::with_default(subscriber, || {
        let _ = runtime.block_on(observed(process!("digest.build"), async {
            note("digest_id", 7);
            note("items", 5);
            note("extractive", 1);
            note("unavailable", 0);
            note("model", "smart");
            let _title = TITLE;
            result
        }));
    });
    let raw = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    let lines = raw
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (lines, raw)
}

#[test]
fn a_built_digest_ends_in_one_line_with_counts_and_no_text() {
    let (lines, raw) = capture(Ok(7));
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["process"], "digest.build");
    assert_eq!(lines[0]["level"], "info");
    assert_eq!(lines[0]["outcome"], "ok");
    assert_eq!(lines[0]["digest_id"], 7);
    assert_eq!(lines[0]["items"], 5);
    assert_eq!(lines[0]["extractive"], 1);
    assert!(!raw.contains("Ипотека"));
}

#[test]
fn a_failed_digest_names_the_kind_of_error_and_not_its_words() {
    let (lines, raw) = capture(Err(DigestError::Invalid(format!("cannot read {TITLE}"))));
    assert_eq!(lines[0]["outcome"], "failed");
    assert_eq!(lines[0]["error"], "invalid_request");
    assert!(!raw.contains("Ипотека"));
}
