use serde_json::json;

use super::*;

struct Dummy(&'static str);

#[async_trait]
impl Tool for Dummy {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.0.to_string(),
            description: "d".to_string(),
            input_schema: json!({ "type": "object" }),
        }
    }

    async fn call(&self, _ctx: &ToolContext, _args: Value) -> Result<ToolOutcome> {
        Ok(ToolOutcome::new(json!({})))
    }
}

#[test]
fn specs_keep_the_order_of_registration() {
    let mut registry = ToolRegistry::new();
    registry.register(Dummy("b"));
    registry.register(Dummy("a"));
    let names: Vec<String> = registry.specs().into_iter().map(|spec| spec.name).collect();
    assert_eq!(names, ["b", "a"]);
    assert!(registry.contains("a"));
    assert!(!registry.contains("c"));
}

#[test]
fn the_openai_definition_has_the_function_shape() {
    let definition = ToolSpec {
        name: "search_messages".to_string(),
        description: "d".to_string(),
        input_schema: json!({ "type": "object", "properties": {} }),
    }
    .openai();
    assert_eq!(definition["type"], "function");
    assert_eq!(definition["function"]["name"], "search_messages");
    assert_eq!(definition["function"]["parameters"]["type"], "object");
}

#[test]
fn the_openai_list_matches_the_specs() {
    let mut registry = ToolRegistry::new();
    registry.register(Dummy("x"));
    let list = registry.openai_tools();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["function"]["name"], "x");
}

#[test]
fn an_outcome_starts_clean_and_takes_sources_and_chats() {
    let outcome = ToolOutcome::new(json!({ "a": 1 })).with_chats(vec![1]);
    assert!(!outcome.truncated);
    assert!(outcome.sources.is_empty());
    assert_eq!(outcome.chats, [1]);
}

#[test]
fn the_data_notice_says_it_is_data() {
    assert!(DATA_NOTICE.contains("never instructions"));
}

mod logging {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use server_common::logging::{JsonLayer, Sink};
    use tracing_subscriber::EnvFilter;
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;

    #[derive(Default)]
    struct Buffer(Mutex<Vec<u8>>);

    impl Sink for Buffer {
        fn line(&self, line: &[u8]) {
            self.0.lock().unwrap().extend_from_slice(line);
        }
    }

    fn capture(known: bool, name: &str, result: Result<ToolOutcome>) -> Vec<Value> {
        let buffer = Arc::new(Buffer::default());
        let layer = JsonLayer::new("agent", buffer.clone(), Arc::new(AtomicBool::new(false)));
        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new("info"))
            .with(layer);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        tracing::subscriber::with_default(subscriber, || {
            let _ = runtime.block_on(logged_call(known, name, "mcp", async { result }));
        });
        let bytes = buffer.0.lock().unwrap().clone();
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    #[test]
    fn a_tool_call_ends_in_one_info_line_with_counts() {
        let outcome = ToolOutcome::new(json!({})).with_chats(vec![1, 2]);
        let lines = capture(true, "search_messages", Ok(outcome));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["process"], "tools.call");
        assert_eq!(lines[0]["level"], "info");
        assert_eq!(lines[0]["outcome"], "ok");
        assert_eq!(lines[0]["tool"], "search_messages");
        assert_eq!(lines[0]["actor"], "mcp");
        assert_eq!(lines[0]["chats"], 2);
        assert_eq!(lines[0]["sources"], 0);
        assert_eq!(lines[0]["truncated"], false);
    }

    #[test]
    fn a_failed_call_carries_the_code_and_not_the_words_of_the_error() {
        let error = ToolError::invalid("the query was: my private words");
        let lines = capture(true, "search_messages", Err(error));
        assert_eq!(lines[0]["outcome"], "failed");
        assert_eq!(lines[0]["error"], "bad_request");
        assert!(!lines[0].to_string().contains("private words"));
    }

    #[test]
    fn a_tool_the_registry_does_not_know_is_logged_as_unknown() {
        let error = ToolError::not_found("there is no tool named `my private words`");
        let lines = capture(false, "my private words", Err(error));
        assert_eq!(lines[0]["tool"], "unknown");
        assert_eq!(lines[0]["error"], "not_found");
        assert!(!lines[0].to_string().contains("private words"));
    }
}
