use axum::http::{HeaderMap, HeaderValue, StatusCode};
use server_common::api::{HEADER_ACTOR, HEADER_CHANNEL};

use super::{bearer, check_headers, tokens_match, valid_actor};

const TOKEN: &str = "s3cret-internal-token";

fn headers(token: Option<&str>, actor: Option<&str>, channel: Option<&str>) -> HeaderMap {
    let mut map = HeaderMap::new();
    if let Some(token) = token {
        map.insert(
            "authorization",
            HeaderValue::from_str(token).expect("a header value"),
        );
    }
    if let Some(actor) = actor {
        map.insert(
            HEADER_ACTOR,
            HeaderValue::from_str(actor).expect("a header value"),
        );
    }
    if let Some(channel) = channel {
        map.insert(
            HEADER_CHANNEL,
            HeaderValue::from_str(channel).expect("a header value"),
        );
    }
    map
}

fn bearer_header() -> String {
    format!("Bearer {TOKEN}")
}

#[test]
fn a_bearer_header_yields_its_token_in_any_case_of_the_scheme() {
    assert_eq!(bearer("Bearer abc"), Some("abc"));
    assert_eq!(bearer("bearer abc"), Some("abc"));
    assert_eq!(bearer("BEARER  abc "), Some("abc"));
    assert_eq!(bearer("Basic abc"), None);
    assert_eq!(bearer("abc"), None);
}

#[test]
fn tokens_compare_equal_only_when_identical() {
    assert!(tokens_match("abc", "abc"));
    assert!(!tokens_match("abc", "abd"));
    assert!(!tokens_match("abc", "abcd"));
    assert!(!tokens_match("abc", ""));
    assert!(tokens_match("", ""));
}

#[test]
fn actors_are_short_and_use_a_safe_alphabet() {
    for good in ["cli", "tg:123456", "mcp", "system:auto", "a.b-c_d"] {
        assert!(valid_actor(good), "{good}");
    }
    for bad in [
        "",
        "has space",
        "semi;colon",
        "новый",
        &"a".repeat(65),
        "new\nline",
    ] {
        assert!(!valid_actor(bad), "{bad}");
    }
}

#[test]
fn a_request_without_a_token_is_unauthorized() {
    let failure = check_headers(TOKEN, &headers(None, Some("cli"), None)).expect_err("a failure");
    assert_eq!(failure.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(failure.code(), "unauthorized");
}

#[test]
fn a_wrong_token_is_unauthorized_and_the_message_does_not_name_it() {
    let given = "Bearer wrong-token-value";
    let failure =
        check_headers(TOKEN, &headers(Some(given), Some("cli"), None)).expect_err("a failure");
    assert_eq!(failure.status(), StatusCode::UNAUTHORIZED);
    assert!(!failure.message().contains("wrong-token-value"));
    assert!(!failure.message().contains(TOKEN));
}

#[test]
fn an_empty_configured_token_accepts_nothing() {
    let failure =
        check_headers("", &headers(Some("Bearer "), Some("cli"), None)).expect_err("a failure");
    assert_eq!(failure.status(), StatusCode::UNAUTHORIZED);
}

#[test]
fn a_missing_or_invalid_actor_is_forbidden() {
    for actor in [None, Some(""), Some("bad actor")] {
        let failure = check_headers(TOKEN, &headers(Some(&bearer_header()), actor, None))
            .expect_err("a failure");
        assert_eq!(failure.status(), StatusCode::FORBIDDEN, "{actor:?}");
        assert_eq!(failure.code(), "forbidden");
    }
}

#[test]
fn the_channel_defaults_to_api_and_unknown_channels_fall_back_to_it() {
    let caller = check_headers(TOKEN, &headers(Some(&bearer_header()), Some("tg:1"), None))
        .expect("accepted");
    assert_eq!(
        (caller.actor.as_str(), caller.channel.as_str()),
        ("tg:1", "api")
    );
    let odd = check_headers(
        TOKEN,
        &headers(Some(&bearer_header()), Some("tg:1"), Some("carrier-pigeon")),
    )
    .expect("accepted");
    assert_eq!(odd.channel, "api");
}

#[test]
fn known_channels_are_kept_in_lower_case_and_only_cli_is_cli() {
    for (given, expected) in [
        ("bot", "bot"),
        ("CLI", "cli"),
        (" mcp ", "mcp"),
        ("scheduler", "scheduler"),
    ] {
        let caller = check_headers(
            TOKEN,
            &headers(Some(&bearer_header()), Some("x"), Some(given)),
        )
        .expect("accepted");
        assert_eq!(caller.channel, expected);
        assert_eq!(caller.is_cli(), expected == "cli");
    }
}
