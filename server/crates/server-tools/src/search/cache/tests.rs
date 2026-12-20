use serde_json::json;

use super::*;

#[test]
fn the_same_request_has_the_same_key_and_another_has_another() {
    let a = key_of(&json!({ "query": "tasa", "limit": 20 }));
    assert_eq!(a, key_of(&json!({ "query": "tasa", "limit": 20 })));
    assert_ne!(a, key_of(&json!({ "query": "tasa", "limit": 21 })));
    assert!(a.starts_with("search:"));
    assert_eq!(a.len(), "search:".len() + 64);
}
