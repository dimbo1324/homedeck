use pretty_assertions::assert_eq;
use serde_json::json;

use super::*;

fn verdict_of(found: &[Finding], name: &str) -> Option<Verdict> {
    found.iter().find(|f| f.name == name).map(|f| f.verdict)
}

#[test]
fn an_error_is_classified_and_never_kept() {
    assert_eq!(
        classify("AuthenticationError: 401 Incorrect API key provided: sk-xxxx"),
        Verdict::Rejected
    );
    assert_eq!(classify("403 permission denied"), Verdict::Rejected);
    assert_eq!(
        classify("The api_key client option must be set"),
        Verdict::NotSet
    );
    // As LiteLLM answered on the first live stack, with every key file empty.
    assert_eq!(
        classify(
            "litellm.APIConnectionError: Missing Gemini API key. Set the GEMINI_API_KEY or \
             GOOGLE_API_KEY environment variable.\nTraceback (most recent call last):\n invalid 401"
        ),
        Verdict::NotSet
    );
    assert_eq!(
        classify("litellm.AuthenticationError: GroqException - Invalid API Key"),
        Verdict::Rejected
    );
    assert_eq!(classify("connection timed out"), Verdict::Unknown);
    assert_eq!(classify("429 rate limit"), Verdict::Unknown);
}

#[test]
fn a_provider_with_one_working_model_is_valid() {
    let health = json!({
        "healthy_endpoints": [{ "model": "gemini/gemini-2.5-flash" }],
        "unhealthy_endpoints": [
            { "model": "gemini/gemini-2.5-flash-lite", "error": "timeout" },
            { "model": "groq/llama-3.3-70b-versatile", "error": "401 invalid api key" },
            { "model": "mistral/mistral-small-latest", "error": "api_key client option must be set" }
        ]
    });
    let found = findings(&health);
    assert_eq!(verdict_of(&found, "gemini_api_key"), Some(Verdict::Valid));
    assert_eq!(verdict_of(&found, "groq_api_key"), Some(Verdict::Rejected));
    assert_eq!(verdict_of(&found, "mistral_api_key"), Some(Verdict::NotSet));
    assert_eq!(verdict_of(&found, "openrouter_api_key"), None);
}

#[test]
fn a_provider_with_an_unreadable_error_is_unknown_and_an_empty_answer_says_nothing() {
    let health = json!({ "unhealthy_endpoints": [{ "model": "openrouter/x", "error": "boom" }] });
    assert_eq!(
        verdict_of(&findings(&health), "openrouter_api_key"),
        Some(Verdict::Unknown)
    );
    assert!(findings(&json!({})).is_empty());
}
