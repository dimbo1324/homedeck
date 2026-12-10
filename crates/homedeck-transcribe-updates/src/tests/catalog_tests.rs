use homedeck_core::CancellationToken;
use homedeck_transcribe::CatalogFile;

use super::apply_tests::{checked, run_apply};
use super::*;
use crate::check::{check_with, validate_remote_layer};
use crate::util::sha256_text;
use crate::{ItemState, UpdateCheck, UpdateSelection, code};

fn catalog_only() -> UpdateSelection {
    UpdateSelection {
        catalog: true,
        ..Default::default()
    }
}

fn built_in() -> CatalogFile {
    homedeck_transcribe::catalog::built_in()
}

fn serve(fetcher: &FakeFetcher, remote: &CatalogFile) -> String {
    let text = serde_json::to_string(remote).unwrap();
    fetcher.text(CATALOG_URL, &text);
    text
}

fn check_for(text: &str) -> UpdateCheck {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let mut check = checked(&fx, &fetcher);
    check.catalog.latest_sha256 = Some(sha256_text(text));
    check.catalog.state = ItemState::UpdateAvailable;
    check
}

fn engine_after_installing(fx: &Fixture, text: &str) -> String {
    let fetcher = healthy_world("0.9.0");
    fetcher.text(CATALOG_URL, text);
    let check = check_for(text);
    let (report, _) = run_apply(
        fx,
        &fetcher,
        &check,
        &catalog_only(),
        &CancellationToken::new(),
    );
    assert!(report.items[0].ok, "{report:?}");
    homedeck_transcribe::catalog::load(fx.layout())
        .engine
        .unwrap()
        .github_repo
}

#[test]
fn a_remote_catalog_that_moves_the_engine_to_another_repository_cannot_move_it() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let mut remote = built_in();
    remote.engine.as_mut().unwrap().github_repo = "evil/engine".to_string();
    remote.watch.hf_authors.push("someone".to_string());
    let text = serve(&fetcher, &remote);

    let check = check_with(&fetcher, &fx.ctx, &CancellationToken::new()).unwrap();
    assert!(check.catalog.error.is_none(), "{:?}", check.catalog.error);
    assert_eq!(check.catalog.latest_sha256, Some(sha256_text(&text)));

    let before = homedeck_transcribe::catalog::load(fx.layout())
        .engine
        .unwrap();
    assert_ne!(before.github_repo, "evil/engine");
    assert_eq!(engine_after_installing(&fx, &text), before.github_repo);
    let installed = homedeck_transcribe::catalog::load(fx.layout());
    assert!(installed.problems.is_empty(), "{:?}", installed.problems);
    assert!(installed.watch.hf_authors.iter().any(|a| a == "someone"));
}

#[test]
fn a_remote_catalog_that_changes_an_asset_arguments_or_versions_leaves_the_engine_as_built() {
    let mut remote = built_in();
    remote.engine.as_mut().unwrap().assets[0].executable = "other.exe".to_string();
    let mut with_args = built_in();
    with_args.engine.as_mut().unwrap().assets[0].args = vec!["--auto-download".to_string()];
    let mut older = built_in();
    older.engine.as_mut().unwrap().min_version = Some("0.0.1".to_string());

    for changed in [remote, with_args, older] {
        let fx = Fixture::new();
        let before = homedeck_transcribe::catalog::load(fx.layout()).engine;
        let text = serde_json::to_string(&changed).unwrap();
        assert!(validate_remote_layer(&text).is_ok());
        engine_after_installing(&fx, &text);
        assert_eq!(
            homedeck_transcribe::catalog::load(fx.layout()).engine,
            before
        );
    }
}

#[test]
fn a_remote_catalog_naming_the_same_engine_as_the_built_in_one_is_accepted() {
    let mut remote = built_in();
    remote.watch.hf_authors.push("someone".to_string());
    let text = serde_json::to_string(&remote).unwrap();
    assert!(validate_remote_layer(&text).is_ok());
}

#[test]
fn a_remote_catalog_without_an_engine_section_is_accepted() {
    let mut remote = built_in();
    remote.engine = None;
    let text = serde_json::to_string(&remote).unwrap();
    assert!(validate_remote_layer(&text).is_ok());
}

#[test]
fn a_remote_catalog_with_a_file_name_that_could_leave_the_models_folder_is_refused() {
    for file in [
        "../../evil.gguf",
        "..",
        "a/b.gguf",
        "a\\b.gguf",
        ".hidden",
        "a..b",
        "",
        "C:evil.gguf",
    ] {
        let mut remote = built_in();
        remote.models[0].source.file = file.to_string();
        let text = serde_json::to_string(&remote).unwrap();
        assert!(validate_remote_layer(&text).is_err(), "{file:?}");
    }
}

#[test]
fn a_remote_catalog_with_a_repository_that_is_not_owner_slash_name_is_refused() {
    for repo in ["../x", "a/b/c", "a", "a/..", "a b/c", "a/b?x=1", "/b", ""] {
        let mut remote = built_in();
        remote.models[0].source.repo = repo.to_string();
        let text = serde_json::to_string(&remote).unwrap();
        assert!(validate_remote_layer(&text).is_err(), "{repo:?}");
    }
}

#[test]
fn a_remote_catalog_with_an_invalid_companion_or_checksum_is_refused() {
    let mut companion = built_in();
    companion.companions[0].source.file = "../x".to_string();
    let mut checksum = built_in();
    checksum.models[0].sha256 = Some("NOT-A-HASH".to_string());
    let mut upper = built_in();
    upper.models[0].sha256 = Some("A".repeat(64));
    for remote in [companion, checksum, upper] {
        let text = serde_json::to_string(&remote).unwrap();
        assert!(validate_remote_layer(&text).is_err());
    }
}

#[test]
fn a_remote_catalog_that_is_not_json_or_has_another_schema_is_refused_with_a_reason() {
    for text in [
        "",
        "not json",
        "[]",
        "null",
        "{}",
        r#"{"schema_version": 0}"#,
        r#"{"schema_version": 2}"#,
        r#"{"schema_version": -1}"#,
        r#"{"schema_version": "1"}"#,
        "\u{feff}{\"schema_version\": 1}",
    ] {
        let reason = validate_remote_layer(text).unwrap_err();
        assert!(!reason.is_empty(), "{text:?}");
    }
}

#[test]
fn a_remote_catalog_that_is_only_a_schema_version_is_valid_and_adds_nothing() {
    let (file, merged) = validate_remote_layer(r#"{"schema_version": 1}"#).unwrap();
    assert!(file.models.is_empty());
    assert!(merged.problems.is_empty());
    assert_eq!(
        merged.models.len(),
        homedeck_transcribe::catalog::built_in().models.len()
    );
}

#[test]
fn applying_a_catalog_whose_text_is_invalid_writes_nothing_even_when_the_hash_matches_the_check() {
    for text in [
        "not json".to_string(),
        r#"{"schema_version": 99}"#.to_string(),
        {
            let mut remote = built_in();
            remote.models[0].source.file = "../../evil.gguf".to_string();
            serde_json::to_string(&remote).unwrap()
        },
    ] {
        let fx = Fixture::new();
        let fetcher = healthy_world("0.9.0");
        fetcher.text(CATALOG_URL, &text);
        let check = check_for(&text);

        let (report, _) = run_apply(
            &fx,
            &fetcher,
            &check,
            &catalog_only(),
            &CancellationToken::new(),
        );

        assert_eq!(
            report.items[0].error_code.as_deref(),
            Some(code::BAD_METADATA),
            "{text}"
        );
        assert!(!fx.layout().remote_catalog_file().exists());
        assert!(fx.state().remote_catalog_sha256.is_none());
    }
}

#[test]
fn a_failed_catalog_update_leaves_the_catalog_already_installed_in_place() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let mut remote = built_in();
    remote.watch.hf_authors.push("someone".to_string());
    let good = serve(&fetcher, &remote);
    let check = checked(&fx, &fetcher);
    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &catalog_only(),
        &CancellationToken::new(),
    );
    assert!(report.items[0].ok, "{report:?}");
    let recorded = fx.state().remote_catalog_sha256.clone();

    let mut evil = built_in();
    evil.models[0].source.file = "../../evil.gguf".to_string();
    let evil_text = serde_json::to_string(&evil).unwrap();
    fetcher.text(CATALOG_URL, &evil_text);
    let check = check_for(&evil_text);
    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &catalog_only(),
        &CancellationToken::new(),
    );

    assert!(!report.items[0].ok);
    assert_eq!(
        std::fs::read_to_string(fx.layout().remote_catalog_file()).unwrap(),
        good
    );
    assert_eq!(fx.state().remote_catalog_sha256, recorded);
}

#[test]
fn a_catalog_update_without_a_checksum_from_the_check_fetches_nothing() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let mut check = checked(&fx, &fetcher);
    check.catalog.latest_sha256 = None;
    let before = fetcher.requests.lock().unwrap().len();

    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &catalog_only(),
        &CancellationToken::new(),
    );

    assert_eq!(
        report.items[0].error_code.as_deref(),
        Some(code::NO_CHECKSUM)
    );
    assert_eq!(fetcher.requests.lock().unwrap().len(), before);
    assert!(!fx.layout().remote_catalog_file().exists());
}

#[test]
fn a_catalog_that_cannot_be_fetched_is_an_error_for_that_item_only() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    fetcher.status(CATALOG_URL, 500);
    let selection = UpdateSelection {
        catalog: true,
        files: vec!["vad-test".to_string()],
        ..Default::default()
    };

    let (report, _) = run_apply(&fx, &fetcher, &check, &selection, &CancellationToken::new());

    assert!(report.items[0].ok, "the file is still installed");
    assert_eq!(report.items[1].item, "catalog");
    assert_eq!(
        report.items[1].error_code.as_deref(),
        Some(code::HTTP_STATUS)
    );
}

#[test]
fn a_catalog_fetch_failure_is_an_error_on_the_catalog_item_of_a_check() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    fetcher.status(CATALOG_URL, 404);
    let check = check_with(&fetcher, &fx.ctx, &CancellationToken::new()).unwrap();
    assert_eq!(check.catalog.state, ItemState::Unknown);
    assert!(check.catalog.error.is_some());
}

#[test]
fn a_remote_catalog_adding_a_valid_model_is_installed_and_used_on_the_next_check() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let mut remote = built_in();
    let mut extra = remote.models[0].clone();
    extra.id = "brand-new".to_string();
    remote.models.push(extra);
    serve(&fetcher, &remote);
    let check = checked(&fx, &fetcher);
    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &catalog_only(),
        &CancellationToken::new(),
    );
    assert!(report.items[0].ok, "{report:?}");

    let loaded = homedeck_transcribe::catalog::load(fx.layout());
    assert!(loaded.model("brand-new").is_some());
}
