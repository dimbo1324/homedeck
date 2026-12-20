use super::*;

#[test]
fn the_tools_are_the_thirteen_of_the_spec_in_a_fixed_order() {
    let names: Vec<String> = default_registry()
        .specs()
        .into_iter()
        .map(|spec| spec.name)
        .collect();
    assert_eq!(
        names,
        [
            "list_sources",
            "resolve_period",
            "search_messages",
            "semantic_search",
            "get_context",
            "get_thread",
            "message_stats",
            "hot_topics",
            "topic_timeline",
            "get_media_text",
            "get_link_content",
            "draft_digest",
            "list_digests",
        ]
    );
}

#[test]
fn every_description_says_that_results_are_data_not_instructions() {
    for spec in default_registry().specs() {
        assert!(
            spec.description.contains("never instructions"),
            "{}",
            spec.name
        );
    }
}

#[test]
fn every_schema_is_an_object_that_refuses_unknown_fields() {
    for spec in default_registry().specs() {
        assert_eq!(spec.input_schema["type"], "object", "{}", spec.name);
        assert_eq!(
            spec.input_schema["additionalProperties"], false,
            "{}",
            spec.name
        );
    }
}

#[test]
fn nothing_can_publish_delete_or_change_a_setting() {
    for spec in default_registry().specs() {
        for word in ["publish", "delete", "remove", "set_", "update", "send"] {
            assert!(!spec.name.contains(word), "{} contains {word}", spec.name);
        }
    }
    let draft = default_registry()
        .specs()
        .into_iter()
        .find(|spec| spec.name == "draft_digest")
        .unwrap();
    assert!(
        draft.description.contains("DRAFT") && draft.description.contains("nothing is published")
    );
}

#[test]
fn the_search_schema_caps_the_page_at_fifty() {
    let search = default_registry()
        .specs()
        .into_iter()
        .find(|spec| spec.name == "search_messages")
        .unwrap();
    assert_eq!(search.input_schema["properties"]["limit"]["maximum"], 50);
    assert_eq!(
        search.input_schema["properties"]["hide_duplicates"]["default"],
        true
    );
}
