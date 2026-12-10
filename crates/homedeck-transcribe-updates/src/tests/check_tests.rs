use homedeck_core::CancellationToken;
use homedeck_transcribe::{EngineBuild, InstalledFile};

use super::*;
use crate::check::check_with;
use crate::{ItemState, NewsKind, UpdateCheck, UpdateError};

fn run(fx: &Fixture, fetcher: &FakeFetcher) -> Result<UpdateCheck, UpdateError> {
    check_with(fetcher, &fx.ctx, &CancellationToken::new())
}

fn file<'a>(check: &'a UpdateCheck, id: &str) -> &'a crate::FileUpdate {
    check.files.iter().find(|file| file.id == id).unwrap()
}

fn engine(check: &UpdateCheck, build: EngineBuild) -> &crate::EngineUpdate {
    check
        .engines
        .iter()
        .find(|engine| engine.build == build)
        .unwrap()
}

fn installed_state(fx: &Fixture, version: &str) {
    let mut state = fx.state();
    state.current.insert(EngineBuild::Gpu, version.to_string());
    state.current.insert(EngineBuild::Cpu, version.to_string());
    fx.layout().write_install_state(&state).unwrap();
}

#[test]
fn an_engine_at_the_latest_version_is_up_to_date() {
    let fx = Fixture::new();
    installed_state(&fx, "0.9.0");
    let check = run(&fx, &healthy_world("0.9.0")).unwrap();
    let gpu = engine(&check, EngineBuild::Gpu);
    assert_eq!(gpu.state, ItemState::UpToDate);
    assert_eq!(gpu.installed_version.as_deref(), Some("0.9.0"));
    assert_eq!(gpu.latest_version.as_deref(), Some("0.9.0"));
    assert_eq!(gpu.asset.as_deref(), Some("engine-gpu.zip"));
    assert_eq!(gpu.published_utc.as_deref(), Some("2026-12-01T10:20:30Z"));
    assert!(gpu.sha256.as_deref().is_some_and(|sha| sha.len() == 64));
    assert!(check.news.iter().all(|n| n.kind != NewsKind::EngineRelease));
}

#[test]
fn a_newer_release_is_an_update_and_news_and_versions_compare_numerically() {
    let fx = Fixture::new();
    installed_state(&fx, "0.8.9");
    let check = run(&fx, &healthy_world("0.8.58")).unwrap();
    assert_eq!(
        engine(&check, EngineBuild::Gpu).state,
        ItemState::UpdateAvailable
    );
    let news: Vec<_> = check
        .news
        .iter()
        .filter(|item| item.kind == NewsKind::EngineRelease)
        .collect();
    assert_eq!(news.len(), 1);
    assert_eq!(
        news[0].url,
        "https://github.com/acme/engine/releases/tag/v0.8.58"
    );
}

#[test]
fn an_engine_found_outside_the_install_state_counts_as_installed() {
    let mut fx = Fixture::new();
    fx.ctx.installed_engine_version =
        Box::new(|build| (build == EngineBuild::Gpu).then(|| "0.8.0".to_string()));
    let check = run(&fx, &healthy_world("0.9.0")).unwrap();
    let gpu = engine(&check, EngineBuild::Gpu);
    assert_eq!(gpu.installed_version.as_deref(), Some("0.8.0"));
    assert_eq!(gpu.state, ItemState::UpdateAvailable);
    assert_eq!(
        engine(&check, EngineBuild::Cpu).state,
        ItemState::NotInstalled
    );
}

#[test]
fn a_release_without_a_digest_cannot_be_installed_and_says_so() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let (gpu, cpu) = engine_zips("0.9.0");
    fetcher.text(RELEASE_URL, &release_json("0.9.0", &gpu, &cpu, false));
    let check = run(&fx, &fetcher).unwrap();
    let update = engine(&check, EngineBuild::Gpu);
    assert_eq!(update.state, ItemState::Unknown);
    assert!(update.error.as_deref().unwrap().contains("checksum"));
}

#[test]
fn a_failing_engine_source_is_that_items_error_only() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    fetcher.status(RELEASE_URL, 500);
    let check = run(&fx, &fetcher).unwrap();
    for update in &check.engines {
        assert_eq!(update.state, ItemState::Unknown);
        assert!(update.error.as_deref().unwrap().contains("500"));
    }
    assert_eq!(file(&check, "vad-test").state, ItemState::NotInstalled);
}

#[test]
fn every_source_failing_fails_the_check() {
    let fx = Fixture::new();
    let error = run(&fx, &FakeFetcher::default()).unwrap_err();
    assert!(matches!(error, UpdateError::Network { .. }), "{error}");
}

#[test]
fn a_cancelled_check_stops() {
    let fx = Fixture::new();
    let cancel = CancellationToken::new();
    cancel.cancel();
    let error = check_with(&healthy_world("0.9.0"), &fx.ctx, &cancel).unwrap_err();
    assert!(matches!(error, UpdateError::Cancelled));
}

#[test]
fn files_are_not_installed_up_to_date_or_updatable() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");

    let check = run(&fx, &fetcher).unwrap();
    let vad = file(&check, "vad-test");
    assert_eq!(vad.state, ItemState::NotInstalled);
    assert_eq!(
        vad.latest_sha256.as_deref(),
        Some(sha_of(VAD_BYTES).as_str())
    );
    assert_eq!(vad.revision.as_deref(), Some(COMMIT));
    assert_eq!(vad.size_bytes, Some(VAD_BYTES.len() as u64));
    assert_eq!(
        vad.last_modified_utc.as_deref(),
        Some("2026-11-01T08:00:00Z")
    );

    std::fs::create_dir_all(fx.layout().models_dir()).unwrap();
    std::fs::write(fx.layout().model_file(VAD_FILE), VAD_BYTES).unwrap();
    let check = run(&fx, &fetcher).unwrap();
    assert_eq!(file(&check, "vad-test").state, ItemState::UpToDate);

    std::fs::write(fx.layout().model_file(VAD_FILE), b"vad v1").unwrap();
    let check = run(&fx, &fetcher).unwrap();
    let vad = file(&check, "vad-test");
    assert_eq!(vad.state, ItemState::UpdateAvailable);
    assert_eq!(
        vad.installed_sha256.as_deref(),
        Some(sha_of(b"vad v1").as_str())
    );
}

#[test]
fn a_local_files_hash_is_computed_once_and_recorded() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    std::fs::create_dir_all(fx.layout().models_dir()).unwrap();
    std::fs::write(fx.layout().model_file(VAD_FILE), VAD_BYTES).unwrap();

    run(&fx, &fetcher).unwrap();
    let recorded = fx.state().files.get(VAD_FILE).cloned().unwrap();
    assert_eq!(recorded.sha256, sha_of(VAD_BYTES));
    assert_eq!(recorded.size_bytes, VAD_BYTES.len() as u64);
    assert!(recorded.installed_utc.ends_with('Z') && recorded.installed_utc.len() == 20);

    let mut state = fx.state();
    state.files.insert(
        VAD_FILE.to_string(),
        InstalledFile {
            sha256: "ee".repeat(32),
            ..recorded
        },
    );
    fx.layout().write_install_state(&state).unwrap();
    let check = run(&fx, &fetcher).unwrap();
    assert_eq!(
        file(&check, "vad-test").installed_sha256.as_deref(),
        Some("ee".repeat(32).as_str()),
        "a recorded hash with the matching size is trusted, not recomputed"
    );
}

#[test]
fn a_changed_size_invalidates_the_recorded_hash() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    std::fs::create_dir_all(fx.layout().models_dir()).unwrap();
    std::fs::write(fx.layout().model_file(VAD_FILE), b"short").unwrap();
    let mut state = fx.state();
    state.files.insert(
        VAD_FILE.to_string(),
        InstalledFile {
            sha256: "ee".repeat(32),
            size_bytes: 999,
            revision: None,
            installed_utc: "2026-01-01T00:00:00Z".to_string(),
            previous: None,
            previous_sha256: None,
        },
    );
    fx.layout().write_install_state(&state).unwrap();
    let check = run(&fx, &fetcher).unwrap();
    assert_eq!(
        file(&check, "vad-test").installed_sha256.as_deref(),
        Some(sha_of(b"short").as_str())
    );
}

#[test]
fn a_file_source_error_does_not_hide_the_others() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    fetcher.status(VAD_URL, 404);
    let check = run(&fx, &fetcher).unwrap();
    let vad = file(&check, "vad-test");
    assert_eq!(vad.state, ItemState::Unknown);
    assert!(vad.error.as_deref().unwrap().contains("404"));
    assert_eq!(file(&check, "m-test").state, ItemState::NotInstalled);
}

#[test]
fn a_file_missing_from_the_repository_or_without_a_checksum_is_an_item_error() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    fetcher.text(
        VAD_URL,
        &format!(r#"{{"sha": "{COMMIT}", "siblings": [{{"rfilename": "other.bin", "size": 1}}]}}"#),
    );
    fetcher.text(
        MODEL_URL,
        &format!(r#"{{"sha": "{COMMIT}", "siblings": [{{"rfilename": "m.gguf", "size": 5}}]}}"#),
    );
    let check = run(&fx, &fetcher).unwrap();
    assert!(
        file(&check, "vad-test")
            .error
            .as_deref()
            .unwrap()
            .contains("not in the repository")
    );
    let model = file(&check, "m-test");
    assert_eq!(model.state, ItemState::Unknown);
    assert!(model.error.as_deref().unwrap().contains("checksum"));
}

#[test]
fn a_catalog_identical_to_the_built_in_one_is_up_to_date() {
    let fx = Fixture::new();
    let check = run(&fx, &healthy_world("0.9.0")).unwrap();
    assert_eq!(check.catalog.state, ItemState::UpToDate);
    assert!(check.catalog.added_models.is_empty());
    assert!(check.catalog.error.is_none());
}

#[test]
fn a_catalog_with_a_new_model_is_an_update_naming_it() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let mut remote = homedeck_transcribe::catalog::built_in();
    let mut extra = remote.models[0].clone();
    extra.id = "brand-new".to_string();
    remote.models.push(extra);
    let text = serde_json::to_string(&remote).unwrap();
    fetcher.text(CATALOG_URL, &text);
    let check = run(&fx, &fetcher).unwrap();
    assert_eq!(check.catalog.state, ItemState::UpdateAvailable);
    assert_eq!(check.catalog.added_models, vec!["brand-new".to_string()]);
    assert_eq!(
        check.catalog.latest_sha256.as_deref(),
        Some(crate::util::sha256_text(&text).as_str())
    );
}

#[test]
fn an_invalid_catalog_is_reported_not_installed() {
    let fx = Fixture::new();
    for body in ["not json", r#"{"schema_version": 99}"#, &{
        let mut remote = homedeck_transcribe::catalog::built_in();
        remote.models[0].id = "Bad Id".to_string();
        serde_json::to_string(&remote).unwrap()
    }] {
        let fetcher = healthy_world("0.9.0");
        fetcher.text(CATALOG_URL, body);
        let check = run(&fx, &fetcher).unwrap();
        assert_eq!(check.catalog.state, ItemState::Unknown, "{body}");
        assert!(check.catalog.error.is_some(), "{body}");
        assert!(check.catalog.latest_sha256.is_none(), "{body}");
    }
}

#[test]
fn a_recorded_catalog_hash_that_matches_is_up_to_date() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let mut remote = homedeck_transcribe::catalog::built_in();
    remote.watch.hf_authors.push("someone".to_string());
    let text = serde_json::to_string(&remote).unwrap();
    fetcher.text(CATALOG_URL, &text);
    let mut state = fx.state();
    state.remote_catalog_sha256 = Some(crate::util::sha256_text(&text));
    fx.layout().write_install_state(&state).unwrap();
    assert_eq!(
        run(&fx, &fetcher).unwrap().catalog.state,
        ItemState::UpToDate
    );
}

#[test]
fn news_lists_unknown_speech_recognition_gguf_repositories_of_watched_authors_only() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    fetcher.text(
        AUTHOR_URL,
        r#"[
          {"id": "cstr/brand-new-GGUF", "lastModified": "2026-12-05T01:02:03.000Z",
           "pipeline_tag": "automatic-speech-recognition"},
          {"id": "cstr/gigaam-multilingual-v2-GGUF", "lastModified": "2026-12-04T00:00:00Z",
           "pipeline_tag": "automatic-speech-recognition"},
          {"id": "cstr/some-tool", "lastModified": "2026-12-03T00:00:00Z",
           "pipeline_tag": "automatic-speech-recognition"},
          {"id": "cstr/an-ocr-GGUF", "lastModified": "2026-12-03T00:00:00Z",
           "pipeline_tag": "image-text-to-text", "tags": ["ocr"]},
          {"id": "cstr/a-voice-GGUF", "lastModified": "2026-12-03T00:00:00Z",
           "pipeline_tag": "text-to-speech"},
          {"id": "cstr/Another-gguf", "createdAt": "2026-12-02T00:00:00Z",
           "tags": ["audio", "ASR"]},
          {"id": "cstr/brand-new-GGUF", "pipeline_tag": "automatic-speech-recognition"}
        ]"#,
    );
    let check = run(&fx, &fetcher).unwrap();
    let titles: Vec<_> = check
        .news
        .iter()
        .filter(|item| item.kind == NewsKind::ModelRepository)
        .map(|item| {
            (
                item.title.as_str(),
                item.url.as_str(),
                item.published_utc.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        titles,
        vec![
            (
                "cstr/brand-new-GGUF",
                "https://huggingface.co/cstr/brand-new-GGUF",
                Some("2026-12-05T01:02:03Z")
            ),
            (
                "cstr/Another-gguf",
                "https://huggingface.co/cstr/Another-gguf",
                Some("2026-12-02T00:00:00Z")
            ),
        ]
    );
    assert!(check.news_errors.is_empty());
}

#[test]
fn a_failing_news_source_is_listed_not_fatal() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    fetcher.status(AUTHOR_URL, 503);
    let check = run(&fx, &fetcher).unwrap();
    assert_eq!(check.news_errors.len(), 1);
    assert!(check.news_errors[0].starts_with("cstr:"));
}

#[test]
fn the_check_is_stamped_in_utc_to_the_second() {
    let fx = Fixture::new();
    let check = run(&fx, &healthy_world("0.9.0")).unwrap();
    assert_eq!(check.checked_utc.len(), 20);
    assert!(check.checked_utc.ends_with('Z'));
}

struct InstallsMeanwhile<'a> {
    inner: &'a FakeFetcher,
    fx: &'a Fixture,
    done: std::sync::atomic::AtomicBool,
}

impl crate::net::Fetcher for InstallsMeanwhile<'_> {
    fn get_text(&self, url: &str) -> Result<String, UpdateError> {
        if !self.done.swap(true, std::sync::atomic::Ordering::SeqCst) {
            let mut state = self.fx.state();
            state.current.insert(EngineBuild::Gpu, "0.9.0".to_string());
            state.previous.insert(EngineBuild::Gpu, "0.8.0".to_string());
            self.fx.layout().write_install_state(&state).unwrap();
        }
        self.inner.get_text(url)
    }

    fn open_download(
        &self,
        url: &str,
        range_from: u64,
    ) -> Result<crate::net::Download, UpdateError> {
        self.inner.open_download(url, range_from)
    }
}

#[test]
fn a_check_recording_hashes_keeps_an_install_that_finished_while_it_ran() {
    let fx = Fixture::new();
    std::fs::create_dir_all(fx.layout().models_dir()).unwrap();
    std::fs::write(fx.layout().model_file(VAD_FILE), VAD_BYTES).unwrap();
    let fetcher = InstallsMeanwhile {
        inner: &healthy_world("0.9.0"),
        fx: &fx,
        done: std::sync::atomic::AtomicBool::new(false),
    };

    check_with(&fetcher, &fx.ctx, &CancellationToken::new()).unwrap();

    let state = fx.state();
    assert_eq!(
        state.current.get(&EngineBuild::Gpu).map(String::as_str),
        Some("0.9.0")
    );
    assert_eq!(
        state.previous.get(&EngineBuild::Gpu).map(String::as_str),
        Some("0.8.0")
    );
    assert_eq!(state.files.get(VAD_FILE).unwrap().sha256, sha_of(VAD_BYTES));
}
