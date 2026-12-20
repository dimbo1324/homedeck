use pretty_assertions::assert_eq;
use proptest::prelude::*;

use super::*;

#[test]
fn urls_are_found_in_order_without_trailing_punctuation() {
    let found =
        extract("see https://a.example/x?utm_source=z, and t.me/chan/12. also www.b.example/p)");
    assert_eq!(
        found,
        [
            "https://a.example/x?utm_source=z",
            "t.me/chan/12",
            "www.b.example/p"
        ]
    );
}

#[test]
fn a_token_is_a_url_by_its_start() {
    assert!(looks_like_url("HTTPS://x.example"));
    assert!(looks_like_url("www.x.example"));
    assert!(looks_like_url("t.me/x"));
    assert!(!looks_like_url("example.com"));
    assert!(!looks_like_url("see"));
}

#[test]
fn tracking_parameters_the_fragment_the_default_port_and_the_host_case_go() {
    assert_eq!(
        normalize("https://Example.COM:443/path?utm_source=a&b=1&fbclid=zz#frag").as_deref(),
        Some("https://example.com/path?b=1")
    );
}

#[test]
fn a_bare_host_gets_a_scheme_and_a_root_slash_goes() {
    assert_eq!(
        normalize("example.com/x").as_deref(),
        Some("https://example.com/x")
    );
    assert_eq!(
        normalize("https://example.com/").as_deref(),
        Some("https://example.com")
    );
}

#[test]
fn something_that_is_not_a_url_is_none() {
    assert_eq!(normalize(""), None);
    assert_eq!(normalize("https://"), None);
}

#[test]
fn only_tracking_parameters_leave_no_query() {
    assert_eq!(
        normalize("https://example.com/a?utm_medium=x&gclid=1").as_deref(),
        Some("https://example.com/a")
    );
}

#[test]
fn the_hash_is_a_stable_sha256_of_the_normalised_url() {
    let hash = url_hash("https://example.com/a");
    assert_eq!(hash.len(), 64);
    assert_eq!(hash, url_hash("https://example.com/a"));
    assert_ne!(hash, url_hash("https://example.com/b"));
}

#[test]
fn the_domain_is_lower_case_without_www() {
    assert_eq!(
        domain("https://www.Example.com/x").as_deref(),
        Some("example.com")
    );
    assert_eq!(domain("not a url"), None);
}

#[test]
fn a_public_telegram_message_link_names_the_user_and_the_message() {
    assert_eq!(
        tme_message("https://t.me/Channel/123"),
        Some(TmeMessage::Public {
            username: "channel".to_string(),
            msg_id: 123
        })
    );
    assert_eq!(
        tme_message("https://t.me/s/channel/5"),
        Some(TmeMessage::Public {
            username: "channel".to_string(),
            msg_id: 5
        })
    );
}

#[test]
fn a_private_telegram_link_names_the_channel_and_the_message_even_in_a_topic() {
    assert_eq!(
        tme_message("https://t.me/c/1234567890/55"),
        Some(TmeMessage::Private {
            channel: 1234567890,
            msg_id: 55
        })
    );
    assert_eq!(
        tme_message("https://t.me/c/1234567890/7/55"),
        Some(TmeMessage::Private {
            channel: 1234567890,
            msg_id: 55
        })
    );
}

#[test]
fn other_telegram_links_are_not_message_links() {
    assert_eq!(tme_message("https://t.me/+AbCdEfGh"), None);
    assert_eq!(tme_message("https://t.me/channel"), None);
    assert_eq!(tme_message("https://example.com/a/1"), None);
}

#[test]
fn the_private_chat_id_has_the_minus_100_prefix() {
    assert_eq!(
        TmeMessage::private_chat_id(1234567890),
        Some(-1001234567890)
    );
}

#[test]
fn telegram_hosts_are_recognised() {
    assert!(is_telegram("https://t.me/x"));
    assert!(is_telegram("https://telegram.me/x"));
    assert!(!is_telegram("https://example.com"));
}

proptest! {
    #[test]
    fn normalising_twice_changes_nothing(
        host in "[a-z]{1,8}\\.(com|org|uy)",
        path in "(/[a-z0-9]{0,5}){0,3}",
        query in proptest::option::of("[a-z]{1,3}=[a-z0-9]{1,3}(&utm_[a-z]{1,3}=[0-9]{1,2})?"),
        fragment in proptest::option::of("[a-z]{0,3}"),
    ) {
        let mut raw = format!("https://{host}{path}");
        if let Some(query) = query {
            raw.push('?');
            raw.push_str(&query);
        }
        if let Some(fragment) = fragment {
            raw.push('#');
            raw.push_str(&fragment);
        }
        if let Some(once) = normalize(&raw) {
            prop_assert_eq!(normalize(&once), Some(once));
        }
    }
}
