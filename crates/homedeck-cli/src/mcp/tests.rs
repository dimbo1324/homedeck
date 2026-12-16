use serde_json::{Value, json};

use super::dispatch::cancels;
use super::protocol::{
    INVALID_PARAMS, METHOD_NOT_FOUND, PARSE_ERROR, PROTOCOL_VERSION, SERVER_NAME,
};
use super::*;

/// A line already in hand is returned even after the input has closed. `poll`
/// must not check `closed` first, or a `notifications/cancelled` that arrived in the same
/// breath as the client closing its pipe is dropped — the one message `poll` exists to
/// catch.
#[test]
fn a_queued_line_survives_the_input_closing() {
    let (sender, receiver) = std::sync::mpsc::channel::<std::io::Result<String>>();
    drop(sender);
    let mut incoming = Incoming::new(&receiver);
    incoming
        .queued
        .push_back("{\"method\":\"notifications/cancelled\"}".to_string());
    incoming.closed = true;

    assert_eq!(
        incoming.poll().as_deref(),
        Some("{\"method\":\"notifications/cancelled\"}")
    );
    // And once it has been handed over, the closed input is the answer again.
    assert!(incoming.poll().is_none());
}

/// Lines come back in the order they arrived, not reversed. `poll` used to take the
/// newest of what it had, which would reorder a client's messages.
#[test]
fn polled_lines_keep_their_arrival_order() {
    let (sender, receiver) = std::sync::mpsc::channel::<std::io::Result<String>>();
    let mut incoming = Incoming::new(&receiver);
    incoming.queued.push_back("first".to_string());
    incoming.queued.push_back("second".to_string());
    drop(sender);

    assert_eq!(incoming.poll().as_deref(), Some("first"));
    assert_eq!(incoming.poll().as_deref(), Some("second"));
}

fn drive(input: &str) -> Vec<Value> {
    let mut output = Vec::new();
    serve(&mut input.as_bytes(), &mut output).unwrap();
    String::from_utf8(output)
        .unwrap()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("every line must be one JSON object"))
        .collect()
}

#[test]
fn initialize_reports_the_version_the_tools_and_the_server() {
    let responses = drive("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\"}\n");

    assert_eq!(responses.len(), 1);
    let result = &responses[0]["result"];
    assert_eq!(result["protocolVersion"], PROTOCOL_VERSION);
    assert_eq!(result["serverInfo"]["name"], SERVER_NAME);
    assert!(result["capabilities"]["tools"].is_object());
    // Resources arrived with the bundle registry, so the declaration has to match:
    // a client either never asks for what is there, or asks for what is not.
    assert!(result["capabilities"]["resources"].is_object());
    assert_eq!(result["capabilities"]["resources"]["subscribe"], false);
    // Capabilities this build still does not implement must not be advertised.
    assert!(result["capabilities"].get("prompts").is_none());
    assert!(result["capabilities"].get("sampling").is_none());
}

#[test]
fn a_notification_is_answered_with_silence() {
    // Answering one is a protocol violation some clients treat as fatal.
    let responses = drive(
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n\
         {\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n",
    );
    assert_eq!(responses.len(), 1, "the notification drew a reply");
    assert_eq!(responses[0]["id"], 1);
}

#[test]
fn every_response_carries_the_id_it_was_asked_with() {
    let responses = drive(
        "{\"jsonrpc\":\"2.0\",\"id\":\"a\",\"method\":\"ping\"}\n\
         {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n",
    );
    assert_eq!(responses[0]["id"], "a");
    assert_eq!(responses[1]["id"], 2);
}

#[test]
fn tools_list_offers_the_project_tools_then_the_archive_tools() {
    let responses = drive("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n");
    let names: Vec<&str> = responses[0]["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names[..4],
        [
            "homedeck_preview",
            "homedeck_scan",
            "homedeck_explain",
            "homedeck_export"
        ]
    );
    assert_eq!(
        names[4..10],
        [
            "telegram_list_sources",
            "telegram_resolve_period",
            "telegram_search",
            "telegram_context",
            "telegram_thread",
            "telegram_stats"
        ]
    );
    assert!(
        names[10..]
            .iter()
            .all(|name| name.starts_with("knowledge_"))
    );
}

#[test]
fn an_unknown_method_is_a_protocol_error_not_a_crash() {
    // `resources/list` used to stand in for "unknown" here; it is implemented now, so
    // the example moved to one that genuinely is not. The rule under test never
    // changed: a method this build does not know is answered, not crashed on.
    let responses = drive("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"prompts/list\"}\n");
    assert_eq!(responses[0]["error"]["code"], METHOD_NOT_FOUND);
}

#[test]
fn unparseable_input_answers_with_a_null_id_rather_than_silence() {
    // Silence would leave the client waiting forever on a message it mis-sent.
    let responses = drive("this is not json\n");
    assert_eq!(responses[0]["error"]["code"], PARSE_ERROR);
    assert_eq!(responses[0]["id"], Value::Null);
}

#[test]
fn a_blank_line_between_messages_is_not_an_error() {
    let responses = drive("\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\n");
    assert_eq!(responses.len(), 1);
}

#[test]
fn a_call_without_a_tool_name_is_a_parameter_error() {
    let responses =
        drive("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{}}\n");
    assert_eq!(responses[0]["error"]["code"], INVALID_PARAMS);
}

#[test]
fn a_tool_that_fails_comes_back_as_a_result_the_model_can_read() {
    let responses = drive(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":\
         {\"name\":\"homedeck_preview\",\"arguments\":{\"project\":\"/nowhere/at/all\"}}}\n",
    );
    assert!(responses[0]["error"].is_null(), "{}", responses[0]);
    assert_eq!(responses[0]["result"]["isError"], true);
    assert!(responses[0]["result"]["content"][0]["text"].is_string());
}

#[test]
fn a_tool_that_succeeds_carries_both_text_and_structured_content() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("main.py"), "print(1)\n").unwrap();
    let line = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":\
         {{\"name\":\"homedeck_explain\",\"arguments\":\
         {{\"project\":{project},\"file\":\"main.py\"}}}}}}\n",
        project = serde_json::to_string(&dir.path().display().to_string()).unwrap()
    );

    let responses = drive(&line);
    let result = &responses[0]["result"];
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["verdict"], "included");
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("included")
    );
}

#[test]
fn a_session_survives_a_bad_message_in_the_middle_of_it() {
    // A client that mis-sends one message must not lose the connection: the
    // failure is per-message, not per-session.
    let responses = drive(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\
         {oops\n\
         {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
    );
    assert_eq!(responses.len(), 3);
    assert_eq!(responses[0]["id"], 1);
    assert_eq!(responses[1]["error"]["code"], PARSE_ERROR);
    assert_eq!(responses[2]["id"], 2);
}

#[test]
fn closing_the_input_ends_the_session_cleanly() {
    // How an MCP client shuts a server down. Treating it as an error would make
    // every clean disconnect look like a crash.
    assert!(drive("").is_empty());
}

// --- The loop's new shape (2026-09-05) -------------------------------------------

#[test]
fn a_tool_call_is_recognised_as_needing_a_worker() {
    let call = pending_tool_call(
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"homedeck_preview","arguments":{"project":"."}}}"#,
    )
    .expect("a well-formed tool call");
    assert_eq!(call.id, json!(7));
    assert_eq!(call.name, "homedeck_preview");
    assert_eq!(call.arguments["project"], ".");
}

/// Everything else falls through to the ordinary handler, which already knows how to
/// say what is wrong with it.
#[test]
fn anything_that_is_not_a_tool_call_falls_through() {
    for line in [
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","method":"tools/call","params":{"name":"x"}}"#, // a notification
        r#"{"jsonrpc":"1.0","id":1,"method":"tools/call","params":{"name":"x"}}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call"}"#, // no params
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{}}"#, // no name
        "not json",
    ] {
        assert!(pending_tool_call(line).is_none(), "{line}");
    }
}

#[test]
fn a_cancellation_matches_only_the_request_it_names() {
    let for_seven =
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}"#;
    assert!(cancels(for_seven, &json!(7)));
    assert!(!cancels(for_seven, &json!(8)));
    // A string id is a legal JSON-RPC id, and must match on its own terms.
    let for_abc =
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"abc"}}"#;
    assert!(cancels(for_abc, &json!("abc")));
    assert!(!cancels(for_abc, &json!(7)));
}

#[test]
fn anything_that_is_not_a_cancellation_is_not_one() {
    for line in [
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled"}"#, // no params
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
        "not json",
    ] {
        assert!(!cancels(line, &json!(1)), "{line}");
    }
}

/// A cancellation for a call that is already over is simply a notification: answered
/// with silence, never with an error.
#[test]
fn a_late_cancellation_is_answered_with_silence() {
    let responses = drive(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n\
         {\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{\"requestId\":1}}\n",
    );
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0]["id"], 1);
}

/// Messages that arrive while a call runs are queued and answered afterwards, in
/// order — the loop buys cancellation, not concurrency.
#[test]
fn messages_arriving_during_a_call_are_answered_in_order() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("main.py"), "print(1)\n").unwrap();
    let project = dir.path().display().to_string().replace('\\', "\\\\");

    let responses = drive(&format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{{\"name\":\"homedeck_preview\",\"arguments\":{{\"project\":\"{project}\"}}}}}}\n\
         {{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}}\n\
         {{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/list\"}}\n"
    ));

    let ids: Vec<&Value> = responses.iter().map(|response| &response["id"]).collect();
    assert_eq!(ids, vec![&json!(1), &json!(2), &json!(3)]);
}

#[test]
fn resources_are_listed_and_read_over_the_protocol() {
    // The registry is process-wide; without this the resources tests replace it
    // while this one is mid-session.
    let _lock = resources::test_guard();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("manifest.json"), "{\"listed\":true}").unwrap();
    super::resources::register_bundle(dir.path(), None);

    let responses = drive(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"resources/list\"}\n\
         {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"resources/read\",\"params\":{\"uri\":\"homedeck://bundle/manifest.json\"}}\n",
    );

    let listed = responses[0]["result"]["resources"].as_array().unwrap();
    assert!(
        listed
            .iter()
            .any(|entry| entry["uri"] == "homedeck://bundle/manifest.json"),
        "{listed:?}"
    );
    assert_eq!(
        responses[1]["result"]["contents"][0]["text"],
        "{\"listed\":true}"
    );
}

#[test]
fn reading_a_resource_that_is_not_registered_is_a_protocol_error() {
    let _lock = resources::test_guard();
    let responses = drive(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"resources/read\",\"params\":{\"uri\":\"file:///etc/passwd\"}}\n",
    );
    assert_eq!(responses[0]["error"]["code"], INVALID_PARAMS);
}

#[test]
fn reading_without_a_uri_says_what_is_missing() {
    let responses =
        drive("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"resources/read\",\"params\":{}}\n");
    assert_eq!(responses[0]["error"]["code"], INVALID_PARAMS);
    assert!(
        responses[0]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("uri")
    );
}
