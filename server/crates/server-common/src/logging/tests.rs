use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use tracing::subscriber::with_default;
use tracing_subscriber::layer::SubscriberExt;

use super::*;
use crate::bus::HandlerError;
use crate::process;

#[derive(Default)]
struct Buffer(Mutex<Vec<u8>>);

impl Sink for Buffer {
    fn line(&self, line: &[u8]) {
        self.0.lock().unwrap().extend_from_slice(line);
    }
}

fn lines(buffer: &Buffer) -> Vec<Value> {
    let bytes = buffer.0.lock().unwrap().clone();
    String::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).expect("every line is one JSON object"))
        .collect()
}

fn subscriber(
    buffer: &Arc<Buffer>,
    starts: bool,
    filter: &str,
) -> impl tracing::Subscriber + Send + Sync {
    let layer = JsonLayer::new(
        "test-svc",
        buffer.clone(),
        Arc::new(AtomicBool::new(starts)),
    );
    tracing_subscriber::registry()
        .with(EnvFilter::new(filter))
        .with(layer)
}

/// Runs `work` on a current-thread runtime under a capturing subscriber.
fn capture<F: std::future::Future>(
    starts: bool,
    filter: &str,
    work: impl FnOnce() -> F,
) -> Vec<Value> {
    let buffer = Arc::new(Buffer::default());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    with_default(subscriber(&buffer, starts, filter), || {
        runtime.block_on(work())
    });
    lines(&buffer)
}

fn without_clock(mut line: Value) -> Value {
    let object = line.as_object_mut().unwrap();
    assert!(
        object
            .remove("ts")
            .unwrap()
            .as_str()
            .unwrap()
            .ends_with('Z')
    );
    if let Some(elapsed) = object.remove("elapsed_ms") {
        assert!(elapsed.is_u64());
    }
    line
}

#[test]
fn an_event_is_one_flat_line_in_the_shared_shape() {
    let lines = capture(false, "info", || async {
        tracing::info!(chat_id = 7_i64, msg_id = 9_i64, "indexed");
    });
    assert_eq!(
        without_clock(lines[0].clone()),
        json!({
            "level": "info", "service": "test-svc", "target": "server_common::logging::tests",
            "msg": "indexed", "chat_id": 7, "msg_id": 9
        })
    );
}

#[test]
fn a_process_ends_with_one_line_carrying_its_outcome_and_duration() {
    let lines = capture(false, "info", || async {
        let span = process!("indexer.chat_sync", chat_id = 7_i64);
        let _: Result<(), String> = observe(span, async {
            note("rows", 12);
            Ok(())
        })
        .await;
    });
    assert_eq!(lines.len(), 1);
    assert_eq!(
        without_clock(lines[0].clone()),
        json!({
            "level": "info", "service": "test-svc", "target": "server_common::logging::tests",
            "msg": "finished", "process": "indexer.chat_sync", "chat_id": 7,
            "outcome": "ok", "rows": 12
        })
    );
}

#[test]
fn every_way_a_process_can_end_is_named() {
    let lines = capture(false, "info", || async {
        let _: Result<(), String> =
            observe(process!("a.fails"), async { Err("disk full".to_string()) }).await;
        let _: Result<(), HandlerError> = observe(process!("a.retries"), async {
            Err(HandlerError::Retry("busy".into()))
        })
        .await;
        let _: Result<(), String> = observe(process!("a.skips"), async {
            skipped();
            Ok(())
        })
        .await;
        let span = process!("a.dropped");
        drop(span.entered());
    });
    let ends: Vec<(&str, &str, Option<&str>)> = lines
        .iter()
        .map(|line| {
            (
                line["process"].as_str().unwrap(),
                line["outcome"].as_str().unwrap(),
                line["error"].as_str(),
            )
        })
        .collect();
    assert_eq!(
        ends,
        vec![
            ("a.fails", "failed", Some("disk full")),
            ("a.retries", "retry", Some("busy")),
            ("a.skips", "skipped", None),
            ("a.dropped", "unfinished", None),
        ]
    );
}

#[test]
fn a_line_inside_nested_processes_names_both_and_inherits_their_fields() {
    let lines = capture(false, "debug", || async {
        let outer = process!("digest.build", digest_id = 3_i64);
        let _: Result<(), String> = observe(outer, async {
            let inner = process!(debug, "digest.compose", item = 2_u64);
            let _: Result<(), String> = observe(inner, async {
                tracing::warn!("model refused");
                Ok(())
            })
            .await;
            Ok(())
        })
        .await;
    });
    let warning = &lines[0];
    assert_eq!(warning["msg"], "model refused");
    assert_eq!(warning["process"], "digest.compose");
    assert_eq!(warning["within"], "digest.build");
    assert_eq!(warning["digest_id"], 3);
    assert_eq!(warning["item"], 2);
    assert_eq!(lines[1]["process"], "digest.compose");
    assert_eq!(lines[1]["level"], "debug");
    assert_eq!(lines[2]["process"], "digest.build");
}

#[test]
fn a_process_does_not_carry_its_work_inline_however_large() {
    async fn large() -> Result<(), String> {
        let held = [0_u8; 64 * 1024];
        tokio::task::yield_now().await;
        std::hint::black_box(&held);
        Ok(())
    }
    assert!(std::mem::size_of_val(&large()) >= 64 * 1024);
    let observed = observe(process!("test.large"), large());
    assert!(
        std::mem::size_of_val(&observed) < 1024,
        "{} bytes",
        std::mem::size_of_val(&observed)
    );
}

#[test]
fn depth_is_a_filter_a_deeper_process_is_silent_at_info() {
    let lines = capture(false, "info", || async {
        let outer = process!("digest.build");
        let _: Result<(), String> = observe(outer, async {
            let _: Result<(), String> =
                observe(process!(debug, "digest.compose"), async { Ok(()) }).await;
            Ok(())
        })
        .await;
    });
    let names: Vec<&str> = lines
        .iter()
        .map(|line| line["process"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["digest.build"]);
}

#[test]
fn start_lines_appear_only_when_asked_for() {
    let quiet = capture(false, "info", || async {
        let _: Result<(), String> = observe(process!("x.run"), async { Ok(()) }).await;
    });
    let loud = capture(true, "info", || async {
        let _: Result<(), String> = observe(process!("x.run"), async { Ok(()) }).await;
    });
    assert_eq!(quiet.len(), 1);
    assert_eq!(loud.len(), 2);
    assert_eq!(loud[0]["msg"], "started");
    assert!(loud[0].get("outcome").is_none());
}

#[test]
fn the_trace_of_the_task_is_on_every_line_and_kept_by_its_processes() {
    let lines = capture(false, "info", || async {
        trace_id::scope("01TRACE".to_string(), async {
            tracing::info!("first");
            let _: Result<(), String> = observe(process!("x.run"), async { Ok(()) }).await;
        })
        .await;
        tracing::info!("outside");
    });
    assert_eq!(lines[0]["trace"], "01TRACE");
    assert_eq!(lines[1]["trace"], "01TRACE");
    assert!(lines[2].get("trace").is_none());
}

#[test]
fn a_received_trace_is_accepted_only_if_it_looks_like_one() {
    assert_eq!(trace_id::accept(Some("01J9ZK3Q8-ab_c")), "01J9ZK3Q8-ab_c");
    for hostile in ["", "has space", "quote\"", "x".repeat(65).as_str(), "текст"] {
        let replaced = trace_id::accept(Some(hostile));
        assert_ne!(replaced, hostile);
        assert_eq!(replaced.len(), 26, "a fresh ULID");
    }
    assert_eq!(trace_id::accept(None).len(), 26);
}

#[test]
fn forbidden_fields_never_reach_a_line_whatever_their_case() {
    let lines = capture(false, "info", || async {
        tracing::info!(
            text = "Привет, это личное",
            Phone = "+59899123456",
            token = "abc",
            chat_id = 1_i64,
            "oops"
        );
        let _: Result<(), String> = observe(process!("x.run"), async {
            note("password", "hunter2");
            Ok(())
        })
        .await;
    });
    let all = serde_json::to_string(&lines).unwrap();
    for secret in ["Привет", "59899123456", "abc\"", "hunter2"] {
        assert!(!all.contains(secret), "{secret} leaked: {all}");
    }
    assert_eq!(lines[0]["text"], guard::REDACTED);
    assert_eq!(lines[0]["Phone"], guard::REDACTED);
    assert_eq!(lines[0]["chat_id"], 1);
    assert_eq!(lines[1]["password"], guard::REDACTED);
}

#[test]
fn credentials_inside_values_are_cut_out() {
    let lines = capture(false, "info", || async {
        tracing::warn!(
            error = "POST failed: Bearer eyJhbGciOiJIUzI1NiJ9.payload, bot123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw, \
                     see t.me/+AbCdEf123456 and postgres://homedeck:pa55w0rd@postgres:5432/homedeck",
            "call failed"
        );
    });
    let error = lines[0]["error"].as_str().unwrap();
    for secret in ["eyJhbGci", "AAHdqTcv", "AbCdEf123456", "pa55w0rd"] {
        assert!(!error.contains(secret), "{secret} leaked: {error}");
    }
    assert!(
        error.contains("postgres:5432/homedeck"),
        "the rest stays readable: {error}"
    );
}

#[test]
fn a_long_value_is_cut_to_the_limit() {
    let long = "z".repeat(guard::MAX_VALUE_CHARS * 3);
    let scrubbed = guard::scrub(&long);
    assert_eq!(scrubbed.chars().count(), guard::MAX_VALUE_CHARS + 1);
    assert!(scrubbed.ends_with('…'));
}

#[test]
fn the_forbidden_list_is_sorted_and_is_the_contract() {
    let mut sorted = guard::FORBIDDEN_FIELDS;
    sorted.sort_unstable();
    assert_eq!(sorted, guard::FORBIDDEN_FIELDS);
    let contract: Value =
        serde_json::from_str(include_str!("../../../../contracts/logging/guard.json")).unwrap();
    let names: Vec<&str> = contract["forbidden_fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(names, guard::FORBIDDEN_FIELDS.to_vec());
    assert_eq!(contract["redacted"], guard::REDACTED);
    assert_eq!(contract["max_value_chars"], guard::MAX_VALUE_CHARS);
}

#[test]
fn settings_become_directives_wider_by_area_deeper_by_level() {
    let config: LoggingConfig = toml::from_str(
        r#"
        level = "warn"
        [services]
        indexer = "debug"
        [areas]
        bus = "trace"
        "server_tools::search" = "debug"
        nonsense = "trace"
        "#,
    )
    .unwrap();
    let indexer = config.directives("indexer");
    assert!(indexer.starts_with("debug,"), "{indexer}");
    assert!(indexer.contains("sqlx=warn"));
    assert!(indexer.contains("server_common::bus=trace"));
    assert!(indexer.contains("server_tools::search=debug"));
    assert!(!indexer.contains("nonsense"));
    assert!(config.directives("agent").starts_with("warn,"));
    assert_eq!(config.unknown_areas(), vec!["nonsense"]);
    EnvFilter::try_new(indexer).expect("tracing accepts what the settings produce");
}

#[test]
fn an_area_can_name_a_library_it_otherwise_silences() {
    let config: LoggingConfig = toml::from_str("[areas]\ndb = \"debug\"").unwrap();
    let directives = config.directives("x");
    let quiet = directives.find("sqlx=warn").unwrap();
    let loud = directives.find("sqlx=debug").unwrap();
    assert!(
        loud > quiet,
        "the later directive for the same target wins: {directives}"
    );
}

#[test]
fn only_the_logging_section_is_read_and_a_broken_one_keeps_the_last() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("server.toml");
    assert_eq!(
        read(&path),
        Some(LoggingConfig::default()),
        "no file: the defaults"
    );
    std::fs::write(
        &path,
        "[owner]\ntimezone = 7\n[logging]\nlevel = \"debug\"\nstarts = true\n",
    )
    .unwrap();
    let read_back = read(&path).unwrap();
    assert_eq!(read_back.level, LogLevel::Debug);
    assert!(read_back.starts);
    std::fs::write(&path, "[logging]\nlevel = \"loud\"\n").unwrap();
    assert_eq!(read(&path), None);
}
