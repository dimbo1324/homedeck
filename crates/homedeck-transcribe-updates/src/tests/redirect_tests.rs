use crate::UpdateError;
use crate::allowlist::ensure_allowed;
use crate::net::{Download, Hop, follow_redirects, resolve_location};

fn done() -> Hop {
    Hop::Done(Download {
        status: 200,
        content_length: Some(0),
        range_start: None,
        reader: Box::new(std::io::empty()),
    })
}

fn refused(result: Result<Download, UpdateError>) -> bool {
    matches!(result, Err(UpdateError::HostNotAllowed { .. }))
}

fn script(start: &str, locations: &[&str]) -> (Result<Download, UpdateError>, Vec<String>) {
    let mut seen: Vec<String> = Vec::new();
    let result = follow_redirects(start, |url| {
        let index = seen.len();
        seen.push(url.to_string());
        Ok(match locations.get(index) {
            Some(location) => Hop::Redirect((*location).to_string()),
            None => done(),
        })
    });
    (result, seen)
}

#[test]
fn a_chain_that_leaves_the_allowlist_and_comes_back_is_stopped_at_the_outside_hop() {
    let (result, seen) = script(
        "https://github.com/a/b/releases/download/v1/x.zip",
        &[
            "https://evil.example/step",
            "https://objects.githubusercontent.com/back",
        ],
    );

    assert!(refused(result));
    assert_eq!(
        seen,
        vec!["https://github.com/a/b/releases/download/v1/x.zip"]
    );
}

#[test]
fn every_hop_of_a_long_allowed_chain_is_checked_not_only_the_first() {
    let (result, seen) = script(
        "https://github.com/a/b/x.zip",
        &[
            "https://objects.githubusercontent.com/one",
            "https://release-assets.githubusercontent.com/two",
            "https://cdn-lfs.huggingface.co/three",
            "https://evil.example/four",
            "https://github.com/five",
        ],
    );

    assert!(refused(result));
    assert_eq!(
        seen.len(),
        4,
        "the fourth URL is refused before it is asked"
    );
    assert!(seen.iter().all(|url| ensure_allowed(url).is_ok()));
}

#[test]
fn a_downgrade_to_http_in_the_middle_of_a_chain_is_refused() {
    let (result, seen) = script(
        "https://huggingface.co/a/resolve/c/f",
        &[
            "https://cdn-lfs.huggingface.co/x",
            "http://cdn-lfs.huggingface.co/x",
        ],
    );

    assert!(refused(result));
    assert_eq!(seen.len(), 2);
}

#[test]
fn a_hop_to_another_port_or_with_credentials_is_refused() {
    for target in [
        "https://github.com:8443/x",
        "https://github.com:80/x",
        "https://user@github.com/x",
        "https://user:secret@github.com/x",
        "https://github.com:443@evil.example/x",
        "https://github.com@evil.example/x",
    ] {
        let (result, seen) = script("https://github.com/a", &[target]);
        assert!(refused(result), "{target}");
        assert_eq!(seen.len(), 1, "{target}");
    }
}

#[test]
fn a_scheme_relative_location_to_another_host_is_refused() {
    for target in [
        "//evil.example/x",
        "//github.com.evil.example/x",
        "//evilgithub.com/x",
    ] {
        let (result, seen) = script("https://github.com/a", &[target]);
        assert!(refused(result), "{target}");
        assert_eq!(seen.len(), 1, "{target}");
    }
}

#[test]
fn a_location_with_a_backslash_or_a_control_character_is_refused() {
    for target in [
        "/\\evil.example/x",
        "\\\\evil.example\\x",
        "https://github.com/x\r\nHost: evil.example",
        "https://github.com/x\0",
        "https://github.com/ x",
    ] {
        let (result, seen) = script("https://github.com/a", &[target]);
        assert!(refused(result), "{target:?}");
        assert_eq!(seen.len(), 1, "{target:?}");
    }
}

#[test]
fn a_location_with_surrounding_whitespace_is_trimmed_then_judged() {
    let (result, seen) = script(
        "https://github.com/a",
        &["  https://objects.githubusercontent.com/x \r\n"],
    );
    assert!(result.is_ok());
    assert_eq!(seen[1], "https://objects.githubusercontent.com/x");

    let (result, _) = script("https://github.com/a", &["  https://evil.example/x \r\n"]);
    assert!(refused(result));
}

#[test]
fn a_location_in_upper_case_is_judged_like_one_in_lower_case() {
    let (result, _) = script(
        "https://github.com/a",
        &["HTTPS://OBJECTS.GITHUBUSERCONTENT.COM/x"],
    );
    assert!(result.is_ok());

    for target in ["HTTPS://EVIL.EXAMPLE/x", "HTTP://GITHUB.COM/x"] {
        let (result, _) = script("https://github.com/a", &[target]);
        assert!(refused(result), "{target}");
    }
}

#[test]
fn an_off_list_start_url_is_refused_before_the_first_request() {
    for start in [
        "http://github.com/a",
        "https://github.com.evil.example/a",
        "https://evilgithub.com/a",
        "https://huggingface.co@evil.example/a",
        "https://github.com./a",
    ] {
        let (result, seen) = script(start, &[]);
        assert!(refused(result), "{start}");
        assert!(seen.is_empty(), "{start}");
    }
}

#[test]
fn an_error_from_a_hop_stops_the_chain_and_is_passed_on() {
    let mut requests = 0;
    let result = follow_redirects("https://github.com/a", |_| {
        requests += 1;
        Err(UpdateError::HttpStatus {
            url: "https://github.com/a".to_string(),
            status: 404,
        })
    });
    assert!(matches!(
        result,
        Err(UpdateError::HttpStatus { status: 404, .. })
    ));
    assert_eq!(requests, 1);
}

#[test]
fn a_relative_location_never_changes_the_host() {
    let base = "https://huggingface.co/a/b/resolve/c/model.gguf?download=true";
    for location in ["x", "../x", "/x", "./x", "x?y=1", "?y=1", ""] {
        let resolved = resolve_location(base, location);
        assert!(
            resolved.starts_with("https://huggingface.co/"),
            "{location:?} -> {resolved}"
        );
        assert!(ensure_allowed(&resolved).is_ok(), "{resolved}");
    }
}

#[test]
fn a_location_that_cannot_be_trusted_is_never_resolved_onto_an_allowed_host() {
    let base = "https://github.com/a/b";
    for location in ["//evil.example/x", "https://evil.example/x"] {
        let resolved = resolve_location(base, location);
        assert!(ensure_allowed(&resolved).is_err(), "{resolved}");
    }
}

#[test]
fn the_error_for_a_refused_url_is_cut_short_so_a_long_query_is_not_echoed() {
    let long = format!("https://evil.example/x?token={}", "s".repeat(1_000));
    let Err(UpdateError::HostNotAllowed { url }) = ensure_allowed(&long) else {
        panic!("must be refused");
    };
    assert_eq!(url.chars().count(), 200);
}

#[test]
fn hosts_that_only_look_like_an_allowed_one_are_refused() {
    for url in [
        "https://github.com./a",
        "https://GITHUB.COM.EVIL.EXAMPLE/a",
        "https://api.github.com.evil.example/a",
        "https://raw.githubusercontent.com.evil.example/a",
        "https://evilraw.githubusercontent.com/a",
        "https://objects.githubusercontent.com.cn/a",
        "https://evil-huggingface.co/a",
        "https://huggingface.com/a",
        "https://huggingface.co.hf.co.evil.example/a",
        "https://xn--hugingface-yfb.co/a",
        "https://\u{ff48}uggingface.co/a",
        "https://github\u{2024}com/a",
        "https://127.0.0.1/a",
        "https://[::1]/a",
        "https://localhost/a",
        "https://2130706433/a",
        "https://github.com%2eevil.example/a",
        "https://github.com%00.evil.example/a",
        "https://github.com:443@evil.example/a",
        "https://evil.example\\.github.com/a",
        "https://evil.example#@github.com/a",
        "https://evil.example?@github.com/a",
        "https://evil.example/@github.com/a",
        "https://evil.example/.github.com/a",
    ] {
        assert!(ensure_allowed(url).is_err(), "{url}");
    }
}

#[test]
fn upper_case_hosts_and_schemes_of_the_allowed_hosts_are_accepted() {
    for url in [
        "https://GITHUB.COM/a",
        "HTTPS://github.com/a",
        "https://Api.GitHub.com/a",
        "https://CDN-LFS.HuggingFace.CO/a",
        "https://github.com:443/a",
        "https://github.com/a?b=c#d",
    ] {
        assert!(ensure_allowed(url).is_ok(), "{url}");
    }
}
