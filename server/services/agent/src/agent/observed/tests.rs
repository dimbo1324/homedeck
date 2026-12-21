use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use server_common::api::AskResponse;
use server_common::logging::{JsonLayer, Sink};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;

use super::*;

const QUESTION: &str = "what did Maria Gonzalez say about the loan on her phone +34 600 123 456";
const ANSWER: &str = "She said the loan is due in March, per the chat Familia Gonzalez";

#[derive(Default)]
struct Buffer(Mutex<Vec<u8>>);

impl Sink for Buffer {
    fn line(&self, line: &[u8]) {
        self.0.lock().unwrap().extend_from_slice(line);
    }
}

fn response() -> AskResponse {
    AskResponse {
        conversation_id: "01HCONVERSATION".to_string(),
        answer_id: 41,
        answer_md: ANSWER.to_string(),
        citations: Vec::new(),
        unverified_citations: Vec::new(),
        model: "gpt-secret-model".to_string(),
        cached: false,
        tool_calls: 3,
        took_ms: 10,
    }
}

fn capture(
    work: impl Future<Output = Result<AskResponse, AgentError>>,
) -> (Vec<Value>, String, Result<AskResponse, AgentError>) {
    let buffer = Arc::new(Buffer::default());
    let layer = JsonLayer::new("agent", buffer.clone(), Arc::new(AtomicBool::new(false)));
    let subscriber = tracing_subscriber::registry()
        .with(EnvFilter::new("info"))
        .with(layer);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let result = tracing::subscriber::with_default(subscriber, || runtime.block_on(ask(work)));
    let raw = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
    let lines = raw
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (lines, raw, result)
}

const ALLOWED: [&str; 13] = [
    "ts",
    "level",
    "service",
    "target",
    "msg",
    "process",
    "outcome",
    "elapsed_ms",
    "conversation",
    "tool_calls",
    "citations",
    "unverified",
    "alias",
];

fn assert_private(raw: &str) {
    for secret in [
        QUESTION,
        "Maria",
        "Gonzalez",
        "600 123 456",
        "loan",
        "March",
    ] {
        assert!(!raw.contains(secret), "{secret} reached the log");
    }
}

#[test]
fn an_answered_question_ends_in_one_line_with_counts_and_no_text() {
    let (lines, raw, result) = capture(async {
        note_conversation("01HCONVERSATION");
        note_answered(&Answered {
            tool_calls: 3,
            citations: 2,
            unverified: 1,
            alias: "smart",
        });
        let _question = QUESTION;
        Ok(response())
    });
    assert!(result.is_ok());
    assert_eq!(lines.len(), 1);
    let line = lines[0].as_object().unwrap();
    assert_eq!(line["process"], "agent.ask");
    assert_eq!(line["level"], "info");
    assert_eq!(line["outcome"], "ok");
    assert_eq!(line["conversation"], "01HCONVERSATION");
    assert_eq!(line["tool_calls"], 3);
    assert_eq!(line["citations"], 2);
    assert_eq!(line["unverified"], 1);
    assert_eq!(line["alias"], "smart");
    for key in line.keys() {
        assert!(ALLOWED.contains(&key.as_str()), "unexpected field {key}");
    }
    assert_private(&raw);
    assert!(!raw.contains("gpt-secret-model"));
}

#[test]
fn an_answer_from_the_cache_says_so() {
    let (lines, _, _) = capture(async {
        note_conversation("01HCONVERSATION");
        note_cached(4);
        Ok(response())
    });
    assert_eq!(lines[0]["outcome"], "ok");
    assert_eq!(lines[0]["cached"], true);
    assert_eq!(lines[0]["citations"], 4);
}

#[test]
fn a_refused_question_fails_with_a_reason_that_does_not_quote_it() {
    let (lines, raw, result) =
        capture(async { Err(AgentError::BadRequest(format!("cannot read {QUESTION}"))) });
    assert!(matches!(result, Err(AgentError::BadRequest(message)) if message.contains("Maria")));
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["outcome"], "failed");
    assert_eq!(lines[0]["error"], "bad_request");
    assert_private(&raw);
}

#[test]
fn a_timeout_and_a_shutdown_have_their_own_reasons() {
    let (lines, _, _) = capture(async { Err(AgentError::Timeout(90)) });
    assert_eq!(lines[0]["error"], "timeout");
    let (lines, _, _) = capture(async { Err(AgentError::ShuttingDown) });
    assert_eq!(lines[0]["error"], "shutting_down");
    let (lines, raw, _) =
        capture(async { Err(AgentError::Upstream(format!("the model said {ANSWER}"))) });
    assert_eq!(lines[0]["error"], "upstream");
    assert_private(&raw);
}
