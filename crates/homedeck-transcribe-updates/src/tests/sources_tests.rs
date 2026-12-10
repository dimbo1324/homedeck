use crate::UpdateError;
use crate::sources::{
    engine_download_url, fetch_author_models, fetch_release, fetch_repo, resolve_url, tag_of,
};
use crate::testing::*;

const SHA: &str = "ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12";

fn is_bad_metadata<T>(result: &Result<T, UpdateError>) -> bool {
    matches!(result, Err(UpdateError::BadMetadata { .. }))
}

#[test]
fn a_repository_that_is_not_owner_slash_name_is_refused_before_any_request() {
    let fetcher = FakeFetcher::default();
    for repo in [
        "../x", "a/../b", "a/b/c", "a", "a/b?x=1", "a/b#x", "a b/c", "a/b\\c", "", "/b", "a/",
    ] {
        assert!(is_bad_metadata(&fetch_release(&fetcher, repo)), "{repo:?}");
        assert!(
            is_bad_metadata(&fetch_repo(&fetcher, repo, None)),
            "{repo:?}"
        );
    }
    assert!(fetcher.requests.lock().unwrap().is_empty());
}

#[test]
fn a_revision_that_could_change_the_path_is_refused_before_any_request() {
    let fetcher = FakeFetcher::default();
    for revision in ["a/b", "..", "a?b", "a#b", "", "a b", "a%2fb"] {
        assert!(
            is_bad_metadata(&fetch_repo(&fetcher, "acme/vad", Some(revision))),
            "{revision:?}"
        );
    }
    assert!(fetcher.requests.lock().unwrap().is_empty());
}

#[test]
fn a_repository_answer_without_a_usable_commit_is_refused() {
    for body in [
        r#"{"siblings": []}"#,
        r#"{"sha": "", "siblings": []}"#,
        r#"{"sha": "a/b", "siblings": []}"#,
        r#"{"sha": "../x", "siblings": []}"#,
        r#"{"sha": null}"#,
        "[]",
        "not json",
        "",
    ] {
        let fetcher = FakeFetcher::default();
        fetcher.text(VAD_URL, body);
        assert!(
            is_bad_metadata(&fetch_repo(&fetcher, VAD_REPO, None)),
            "{body:?}"
        );
    }
}

#[test]
fn a_revision_url_is_asked_for_when_a_revision_is_given() {
    let fetcher = FakeFetcher::default();
    let url = format!("https://huggingface.co/api/models/acme/vad/revision/{COMMIT}?blobs=true");
    fetcher.text(
        &url,
        &repo_json(VAD_REPO, VAD_FILE, b"x", "2026-01-01T00:00:00Z"),
    );
    let info = fetch_repo(&fetcher, VAD_REPO, Some(COMMIT)).unwrap();
    assert_eq!(info.sha, COMMIT);
}

#[test]
fn a_sibling_checksum_is_normalised_and_a_malformed_one_is_dropped() {
    let fetcher = FakeFetcher::default();
    fetcher.text(
        VAD_URL,
        &format!(
            r#"{{"sha": "{COMMIT}", "siblings": [
                {{"rfilename": "upper.bin", "size": 3, "lfs": {{"sha256": "{upper}"}}}},
                {{"rfilename": "short.bin", "size": 3, "lfs": {{"sha256": "abc"}}}},
                {{"rfilename": "nonhex.bin", "lfs": {{"sha256": "{nonhex}", "size": 9}}}},
                {{"rfilename": "plain.bin", "size": 5}}
            ]}}"#,
            upper = SHA.to_ascii_uppercase(),
            nonhex = "z".repeat(64),
        ),
    );
    let info = fetch_repo(&fetcher, VAD_REPO, None).unwrap();
    assert_eq!(
        info.sibling("upper.bin").unwrap().sha256.as_deref(),
        Some(SHA)
    );
    assert_eq!(info.sibling("short.bin").unwrap().sha256, None);
    let nonhex = info.sibling("nonhex.bin").unwrap();
    assert_eq!(nonhex.sha256, None);
    assert_eq!(nonhex.size, Some(9), "the size falls back to the LFS one");
    assert_eq!(info.sibling("plain.bin").unwrap().sha256, None);
    assert!(info.sibling("absent.bin").is_none());
}

#[test]
fn a_file_is_resolved_at_the_commit_with_its_name_percent_encoded() {
    assert_eq!(
        resolve_url("acme/vad", COMMIT, "a b.bin"),
        format!("https://huggingface.co/acme/vad/resolve/{COMMIT}/a%20b.bin")
    );
    let hostile = resolve_url("acme/vad", COMMIT, "../../evil?x=1#y");
    assert!(!hostile.contains("/../"));
    assert!(!hostile.contains('?') && !hostile.contains('#'));
    assert!(crate::allowlist::ensure_allowed(&hostile).is_ok());
}

#[test]
fn an_engine_asset_url_encodes_the_tag_and_the_asset() {
    assert_eq!(
        engine_download_url("acme/engine", "v1.2", "engine gpu.zip"),
        "https://github.com/acme/engine/releases/download/v1.2/engine%20gpu.zip"
    );
    let hostile = engine_download_url("acme/engine", "../x", "../../y.zip");
    assert!(!hostile.contains("/../"), "{hostile}");
    assert!(crate::allowlist::ensure_allowed(&hostile).is_ok());
}

#[test]
fn the_tag_comes_from_the_release_page_url_when_it_is_a_plain_name() {
    assert_eq!(
        tag_of(Some("https://github.com/a/b/releases/tag/v0.9.0"), "0.9.0"),
        "v0.9.0"
    );
    assert_eq!(
        tag_of(
            Some("https://github.com/a/b/releases/tag/v0.9.0?x=1#y"),
            "0.9.0"
        ),
        "v0.9.0"
    );
    assert_eq!(
        tag_of(
            Some("https://github.com/a/b/releases/tag/v0.9.0/extra"),
            "0.9.0"
        ),
        "v0.9.0"
    );
    assert_eq!(
        tag_of(
            Some("https://github.com/a/b/releases/tag/engine-0.9"),
            "0.9.0"
        ),
        "engine-0.9"
    );
}

#[test]
fn a_release_page_url_that_names_no_usable_tag_falls_back_to_v_and_the_version() {
    for url in [
        None,
        Some("https://github.com/a/b/releases/latest"),
        Some("https://github.com/a/b/releases/tag/"),
        Some("https://github.com/a/b/releases/tag/.."),
        Some("https://github.com/a/b/releases/tag/%2e%2e"),
        Some("https://github.com/a/b/releases/tag/a%2Fb"),
        Some("not a url"),
    ] {
        assert_eq!(tag_of(url, "0.9.0"), "v0.9.0", "{url:?}");
    }
}

#[test]
fn a_release_answer_is_read_for_its_version_assets_and_utc_time() {
    let fetcher = FakeFetcher::default();
    let gpu = b"gpu".to_vec();
    let cpu = b"cpu".to_vec();
    fetcher.text(RELEASE_URL, &release_json("0.9.0", &gpu, &cpu, true));
    let release = fetch_release(&fetcher, ENGINE_REPO).unwrap();
    assert_eq!(release.version, "0.9.0");
    assert_eq!(
        release.published_utc.as_deref(),
        Some("2026-12-01T10:20:30Z")
    );
    let asset = release.asset("engine-gpu.zip").unwrap();
    assert_eq!(asset.size, Some(3));
    assert_eq!(asset.sha256, Some(sha_of(&gpu)));
    assert!(release.asset("engine-GPU.zip").is_none(), "names are exact");
    assert!(release.asset("../engine-gpu.zip").is_none());
}

#[test]
fn a_release_digest_that_is_not_a_sha256_is_not_a_checksum() {
    for digest in [
        "md5:d41d8cd98f00b204e9800998ecf8427e",
        "sha256:abc",
        "sha512:abcd",
        "",
        "garbage",
    ] {
        let fetcher = FakeFetcher::default();
        fetcher.text(
            RELEASE_URL,
            &format!(
                r#"{{"tag_name": "v1", "assets": [{{"name": "a.zip", "size": 1, "digest": "{digest}"}}]}}"#
            ),
        );
        let release = fetch_release(&fetcher, ENGINE_REPO).unwrap();
        assert_eq!(release.asset("a.zip").unwrap().sha256, None, "{digest:?}");
    }
}

#[test]
fn a_release_answer_that_is_not_one_is_refused() {
    for body in [
        "not json",
        "{}",
        r#"{"tag_name": ""}"#,
        r#"{"tag_name": "v"}"#,
        r#"{"tag_name": 5}"#,
        r#"{"tag_name": "v1", "assets": "none"}"#,
        r#"{"tag_name": "v1", "assets": [{"size": 1}]}"#,
        "[]",
    ] {
        let fetcher = FakeFetcher::default();
        fetcher.text(RELEASE_URL, body);
        assert!(
            is_bad_metadata(&fetch_release(&fetcher, ENGINE_REPO)),
            "{body:?}"
        );
    }
}

#[test]
fn a_release_without_assets_is_still_a_release() {
    let fetcher = FakeFetcher::default();
    fetcher.text(RELEASE_URL, r#"{"tag_name": "V2.0"}"#);
    let release = fetch_release(&fetcher, ENGINE_REPO).unwrap();
    assert_eq!(release.version, "2.0");
    assert!(release.asset("anything").is_none());
}

#[test]
fn a_failing_status_from_the_release_endpoint_is_passed_on() {
    let fetcher = FakeFetcher::default();
    fetcher.status(RELEASE_URL, 404);
    assert!(matches!(
        fetch_release(&fetcher, ENGINE_REPO),
        Err(UpdateError::HttpStatus { status: 404, .. })
    ));
    fetcher.status(RELEASE_URL, 403);
    assert!(matches!(
        fetch_release(&fetcher, ENGINE_REPO),
        Err(UpdateError::HttpStatus { status: 403, .. })
    ));
}

#[test]
fn an_author_list_keeps_only_models_with_an_id_and_marks_speech_recognition() {
    let fetcher = FakeFetcher::default();
    fetcher.text(
        AUTHOR_URL,
        r#"[
          {"id": "cstr/a-GGUF", "pipeline_tag": "automatic-speech-recognition", "lastModified": "2026-11-01T01:02:03.456Z"},
          {"modelId": "cstr/b-GGUF", "tags": ["ASR"], "createdAt": "2026-10-01T00:00:00Z"},
          {"id": "cstr/c-GGUF", "tags": ["text-generation"]},
          {"pipeline_tag": "automatic-speech-recognition"}
        ]"#,
    );
    let models = fetch_author_models(&fetcher, "cstr").unwrap();
    assert_eq!(models.len(), 3);
    assert!(models[0].speech_recognition && models[1].speech_recognition);
    assert!(!models[2].speech_recognition);
    assert_eq!(
        models[0].published_utc.as_deref(),
        Some("2026-11-01T01:02:03Z")
    );
    assert_eq!(
        models[1].published_utc.as_deref(),
        Some("2026-10-01T00:00:00Z")
    );
}

#[test]
fn an_author_name_is_percent_encoded_into_the_list_url() {
    let fetcher = FakeFetcher::default();
    let _ = fetch_author_models(&fetcher, "a&limit=1000/../x");
    let requests = fetcher.requests.lock().unwrap();
    let (url, _) = requests.last().unwrap();
    assert!(url.contains("author=a%26limit%3D1000%2F..%2Fx&"), "{url}");
}

#[test]
fn an_author_answer_that_is_not_a_list_is_refused() {
    for body in ["{}", "not json", r#"{"error": "rate limited"}"#] {
        let fetcher = FakeFetcher::default();
        fetcher.text(AUTHOR_URL, body);
        assert!(
            is_bad_metadata(&fetch_author_models(&fetcher, "cstr")),
            "{body:?}"
        );
    }
}
