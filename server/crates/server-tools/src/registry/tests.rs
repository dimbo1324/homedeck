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
