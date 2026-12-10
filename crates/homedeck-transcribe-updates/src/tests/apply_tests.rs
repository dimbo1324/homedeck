use std::sync::{Arc, Mutex};

use homedeck_core::CancellationToken;
use homedeck_transcribe::EngineBuild;

use super::*;
use crate::apply::apply_with;
use crate::check::check_with;
use crate::{ApplyEvent, ApplyPhase, ApplyReport, UpdateCheck, UpdateSelection, code};

pub(super) fn checked(fx: &Fixture, fetcher: &FakeFetcher) -> UpdateCheck {
    check_with(fetcher, &fx.ctx, &CancellationToken::new()).unwrap()
}

pub(super) fn run_apply(
    fx: &Fixture,
    fetcher: &FakeFetcher,
    check: &UpdateCheck,
    selection: &UpdateSelection,
    cancel: &CancellationToken,
) -> (ApplyReport, Vec<ApplyEvent>) {
    let events = Mutex::new(Vec::new());
    let report = apply_with(fetcher, &fx.ctx, check, selection, cancel, &|event| {
        events.lock().unwrap().push(event);
    })
    .unwrap();
    (report, events.into_inner().unwrap())
}

pub(super) fn only_engine(build: EngineBuild) -> UpdateSelection {
    UpdateSelection {
        engines: vec![build],
        ..Default::default()
    }
}

pub(super) fn only_file(id: &str) -> UpdateSelection {
    UpdateSelection {
        files: vec![id.to_string()],
        ..Default::default()
    }
}

pub(super) fn install_engine_version(fx: &Fixture, version: &str) {
    let fetcher = healthy_world(version);
    let check = checked(fx, &fetcher);
    let (report, _) = run_apply(
        fx,
        &fetcher,
        &check,
        &only_engine(EngineBuild::Gpu),
        &CancellationToken::new(),
    );
    assert!(report.items[0].ok, "{:?}", report.items[0]);
}

#[test]
fn an_engine_zip_is_downloaded_unpacked_tested_and_recorded() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let fx = Fixture::with_smoke(move |path, args| {
        assert!(path.is_file());
        seen.lock()
            .unwrap()
            .push((path.to_path_buf(), args.to_vec()));
        Ok("0.9.0".to_string())
    });
    let hand_made = fx.layout().root().join("crispasr-vulkan");
    std::fs::create_dir_all(&hand_made).unwrap();
    std::fs::write(hand_made.join("crispasr.exe"), b"mine").unwrap();

    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    let (report, events) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_engine(EngineBuild::Gpu),
        &CancellationToken::new(),
    );

    assert_eq!(report.items.len(), 1);
    let item = &report.items[0];
    assert!(item.ok, "{item:?}");
    assert_eq!(item.item, "engine:gpu");
    assert_eq!(item.installed.as_deref(), Some("0.9.0"));
    assert!(!report.cancelled);

    let dir = fx.layout().engines_dir().join("crispasr-0.9.0-gpu");
    assert!(dir.join("engine-1/bin/crispasr.exe").is_file());
    let state = fx.state();
    assert_eq!(
        state.current.get(&EngineBuild::Gpu).map(String::as_str),
        Some("0.9.0")
    );
    assert!(!state.previous.contains_key(&EngineBuild::Gpu));
    let record = &state.engines[0];
    assert_eq!(record.dir, "engines/crispasr-0.9.0-gpu");
    assert_eq!(
        record.executable,
        "engines/crispasr-0.9.0-gpu/engine-1/bin/crispasr.exe"
    );
    assert_eq!(
        record.archive_sha256,
        check.engines[0].sha256.clone().unwrap()
    );
    assert!(fx.layout().root().join(&record.executable).is_file());

    assert_eq!(calls.lock().unwrap().len(), 1);
    assert!(
        !fx.layout()
            .engines_dir()
            .join(".crispasr-0.9.0-gpu.tmp")
            .exists(),
        "the temporary folder is renamed away"
    );
    assert_eq!(
        std::fs::read(hand_made.join("crispasr.exe")).unwrap(),
        b"mine"
    );
    let leftovers: Vec<_> = std::fs::read_dir(fx.layout().downloads_dir())
        .unwrap()
        .flatten()
        .collect();
    assert!(leftovers.is_empty(), "no archive or part is left behind");

    let phases: Vec<_> = events.iter().map(|event| event.phase).collect();
    for phase in [
        ApplyPhase::Downloading,
        ApplyPhase::Verifying,
        ApplyPhase::Extracting,
        ApplyPhase::SmokeTest,
        ApplyPhase::Installing,
        ApplyPhase::Done,
    ] {
        assert!(phases.contains(&phase), "{phase:?} in {phases:?}");
    }
    assert!(
        events
            .iter()
            .all(|event| event.index == 1 && event.total == 1)
    );
    let last_download = events
        .iter()
        .rfind(|event| event.phase == ApplyPhase::Downloading)
        .unwrap();
    assert_eq!(Some(last_download.bytes_done), last_download.bytes_total);
}

#[test]
fn a_failing_smoke_test_installs_nothing() {
    for answer in [Err("segfault".to_string()), Ok("0.1.0".to_string())] {
        let fx = Fixture::with_smoke(move |_, _| answer.clone());
        let fetcher = healthy_world("0.9.0");
        let check = checked(&fx, &fetcher);
        let (report, _) = run_apply(
            &fx,
            &fetcher,
            &check,
            &only_engine(EngineBuild::Gpu),
            &CancellationToken::new(),
        );
        let item = &report.items[0];
        assert!(!item.ok);
        assert_eq!(item.error_code.as_deref(), Some(code::SMOKE_TEST_FAILED));
        assert!(fx.state().engines.is_empty());
        assert!(fx.state().current.is_empty());
        let engines: Vec<_> = std::fs::read_dir(fx.layout().engines_dir())
            .unwrap()
            .flatten()
            .collect();
        assert!(engines.is_empty(), "the temporary folder is removed");
    }
}

#[test]
fn an_archive_without_the_executable_is_refused() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let empty = zip_with_executable("other.exe", b"x");
    fetcher.text(RELEASE_URL, &release_json("0.9.0", &empty, &empty, true));
    fetcher.file(
        &engine_download_url("0.9.0", "engine-gpu.zip"),
        FakeFile::new(empty),
    );
    let check = checked(&fx, &fetcher);
    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_engine(EngineBuild::Gpu),
        &CancellationToken::new(),
    );
    assert_eq!(
        report.items[0].error_code.as_deref(),
        Some(code::EXTRACT_FAILED)
    );
    assert!(fx.state().engines.is_empty());
}

#[test]
fn a_checksum_mismatch_installs_nothing_and_removes_the_part() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    fetcher.file(
        &engine_download_url("0.9.0", "engine-gpu.zip"),
        FakeFile::new(b"tampered".to_vec()),
    );
    let (report, events) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_engine(EngineBuild::Gpu),
        &CancellationToken::new(),
    );
    assert_eq!(
        report.items[0].error_code.as_deref(),
        Some(code::CHECKSUM_MISMATCH)
    );
    assert_eq!(fx.state(), homedeck_transcribe::InstallState::default());
    assert!(
        !fx.layout()
            .downloads_dir()
            .join("engine-gpu.zip.part")
            .exists()
    );
    assert!(
        !fx.layout()
            .engines_dir()
            .join("crispasr-0.9.0-gpu")
            .exists()
    );
    assert_eq!(events.last().unwrap().phase, ApplyPhase::Failed);
    assert!(events.last().unwrap().error.is_some());
}

#[test]
fn a_release_without_a_digest_is_not_installed() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let (gpu, cpu) = engine_zips("0.9.0");
    fetcher.text(RELEASE_URL, &release_json("0.9.0", &gpu, &cpu, false));
    let check = checked(&fx, &fetcher);
    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_engine(EngineBuild::Gpu),
        &CancellationToken::new(),
    );
    assert_eq!(
        report.items[0].error_code.as_deref(),
        Some(code::NO_CHECKSUM)
    );
    assert!(
        fetcher
            .download_requests(&engine_download_url("0.9.0", "engine-gpu.zip"))
            .is_empty()
    );
}

#[test]
fn a_newer_engine_keeps_the_old_one_for_a_rollback_and_drops_the_one_before() {
    let fx = Fixture::new();
    install_engine_version(&fx, "0.9.0");
    install_engine_version(&fx, "0.10.0");
    let state = fx.state();
    assert_eq!(state.current[&EngineBuild::Gpu], "0.10.0");
    assert_eq!(state.previous[&EngineBuild::Gpu], "0.9.0");
    assert!(
        fx.layout()
            .engines_dir()
            .join("crispasr-0.9.0-gpu")
            .is_dir()
    );

    install_engine_version(&fx, "0.11.0");
    let state = fx.state();
    assert_eq!(state.current[&EngineBuild::Gpu], "0.11.0");
    assert_eq!(state.previous[&EngineBuild::Gpu], "0.10.0");
    assert_eq!(state.engines.len(), 2);
    assert!(
        !fx.layout()
            .engines_dir()
            .join("crispasr-0.9.0-gpu")
            .exists()
    );
    assert!(
        fx.layout()
            .engines_dir()
            .join("crispasr-0.10.0-gpu")
            .is_dir()
    );
    assert!(
        fx.layout()
            .engines_dir()
            .join("crispasr-0.11.0-gpu")
            .is_dir()
    );
}

#[test]
fn an_asset_shared_by_two_builds_is_downloaded_once() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let fx = Fixture::with_smoke(move |_, args| {
        seen.lock().unwrap().push(args.to_vec());
        Ok("0.9.0".to_string())
    });
    let local = r#"{"schema_version": 1, "engine": {"github_repo": "acme/engine", "assets": [
        {"os": "windows", "arch": "x86_64", "build": "gpu", "asset": "engine-gpu.zip", "executable": "crispasr.exe"},
        {"os": "windows", "arch": "x86_64", "build": "cpu", "asset": "engine-gpu.zip", "executable": "crispasr.exe", "args": ["--gpu-backend", "cpu"]}
    ]}}"#;
    std::fs::write(fx.layout().local_catalog_file(), local).unwrap();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    let selection = UpdateSelection {
        engines: vec![EngineBuild::Gpu, EngineBuild::Cpu],
        ..Default::default()
    };
    let (report, _) = run_apply(&fx, &fetcher, &check, &selection, &CancellationToken::new());
    assert!(report.items.iter().all(|item| item.ok), "{report:?}");
    assert_eq!(
        fetcher
            .download_requests(&engine_download_url("0.9.0", "engine-gpu.zip"))
            .len(),
        1
    );
    let calls = calls.lock().unwrap();
    assert_eq!(calls[0], Vec::<String>::new());
    assert_eq!(
        calls[1],
        vec!["--gpu-backend".to_string(), "cpu".to_string()]
    );
    assert_eq!(fx.state().current.len(), 2);
}

#[test]
fn a_file_replaces_the_old_one_which_is_kept_beside_it() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    std::fs::create_dir_all(fx.layout().models_dir()).unwrap();
    std::fs::write(fx.layout().model_file(VAD_FILE), b"vad model, version ONE").unwrap();
    let check = checked(&fx, &fetcher);

    let (report, events) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_file("vad-test"),
        &CancellationToken::new(),
    );
    assert!(report.items[0].ok, "{report:?}");
    assert_eq!(
        report.items[0].installed.as_deref(),
        Some(sha_of(VAD_BYTES).as_str())
    );
    assert_eq!(
        std::fs::read(fx.layout().model_file(VAD_FILE)).unwrap(),
        VAD_BYTES
    );
    assert_eq!(
        std::fs::read(fx.layout().previous_models_dir().join(VAD_FILE)).unwrap(),
        b"vad model, version ONE"
    );
    let entry = &fx.state().files[VAD_FILE];
    assert_eq!(entry.sha256, sha_of(VAD_BYTES));
    assert_eq!(entry.size_bytes, VAD_BYTES.len() as u64);
    assert_eq!(entry.revision.as_deref(), Some(COMMIT));
    assert_eq!(entry.previous.as_deref(), Some("models/previous/vad.bin"));
    assert_eq!(
        entry.previous_sha256.as_deref(),
        Some(sha_of(b"vad model, version ONE").as_str()),
        "the check had already hashed the old file"
    );
    assert!(entry.installed_utc.ends_with('Z'));
    assert!(!fx.layout().downloads_dir().join("vad.bin.part").exists());
    assert_eq!(events.last().unwrap().phase, ApplyPhase::Done);

    let again = checked(&fx, &fetcher);
    assert_eq!(
        again
            .files
            .iter()
            .find(|f| f.id == "vad-test")
            .unwrap()
            .state,
        crate::ItemState::UpToDate
    );
}

#[test]
fn a_new_file_needs_no_previous() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_file("m-test"),
        &CancellationToken::new(),
    );
    assert!(report.items[0].ok);
    let entry = &fx.state().files[MODEL_FILE];
    assert!(entry.previous.is_none() && entry.previous_sha256.is_none());
    assert!(!fx.layout().previous_models_dir().exists());
}

#[test]
fn a_file_download_resumes_from_the_part_when_the_server_answers_206() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    std::fs::create_dir_all(fx.layout().downloads_dir()).unwrap();
    std::fs::write(
        fx.layout().downloads_dir().join("vad.bin.part"),
        &VAD_BYTES[..7],
    )
    .unwrap();

    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_file("vad-test"),
        &CancellationToken::new(),
    );
    assert!(report.items[0].ok, "{report:?}");
    assert_eq!(fetcher.download_requests(&vad_download_url()), vec![7]);
    assert_eq!(
        std::fs::read(fx.layout().model_file(VAD_FILE)).unwrap(),
        VAD_BYTES
    );
}

#[test]
fn a_file_download_restarts_when_the_server_answers_200() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    let mut file = FakeFile::new(VAD_BYTES.to_vec());
    file.honour_range = false;
    fetcher.file(&vad_download_url(), file);
    std::fs::create_dir_all(fx.layout().downloads_dir()).unwrap();
    std::fs::write(
        fx.layout().downloads_dir().join("vad.bin.part"),
        b"stale bytes",
    )
    .unwrap();

    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_file("vad-test"),
        &CancellationToken::new(),
    );
    assert!(report.items[0].ok, "{report:?}");
    assert_eq!(fetcher.download_requests(&vad_download_url()), vec![11]);
    assert_eq!(
        std::fs::read(fx.layout().model_file(VAD_FILE)).unwrap(),
        VAD_BYTES
    );
}

#[test]
fn cancelling_mid_download_keeps_the_part_and_changes_nothing_else() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let cancel = CancellationToken::new();
    let bytes = vec![b'z'; 200_000];
    let sha = sha_of(&bytes);
    fetcher.text(
        VAD_URL,
        &format!(
            r#"{{"sha": "{COMMIT}", "siblings": [{{"rfilename": "vad.bin", "size": {}, "lfs": {{"sha256": "{sha}"}}}}]}}"#,
            bytes.len()
        ),
    );
    let check = checked(&fx, &fetcher);
    let mut file = FakeFile::new(bytes);
    file.cancel_after = Some((cancel.clone(), 70_000));
    fetcher.file(&vad_download_url(), file);

    let selection = UpdateSelection {
        files: vec!["vad-test".to_string(), "m-test".to_string()],
        ..Default::default()
    };
    let (report, events) = run_apply(&fx, &fetcher, &check, &selection, &cancel);
    assert!(report.cancelled);
    assert_eq!(report.items.len(), 1, "the rest is not started");
    assert_eq!(report.items[0].error_code.as_deref(), Some(code::CANCELLED));
    assert_eq!(events.last().unwrap().phase, ApplyPhase::Cancelled);
    let part = fx.layout().downloads_dir().join("vad.bin.part");
    assert!(part.is_file() && std::fs::metadata(&part).unwrap().len() > 0);
    assert!(!fx.layout().model_file(VAD_FILE).exists());
    assert!(fx.state().files.is_empty());
}

#[test]
fn one_failing_item_does_not_stop_the_others() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    fetcher.file(&vad_download_url(), FakeFile::new(b"corrupted".to_vec()));
    let selection = UpdateSelection {
        files: vec!["vad-test".to_string(), "m-test".to_string()],
        ..Default::default()
    };
    let (report, events) = run_apply(&fx, &fetcher, &check, &selection, &CancellationToken::new());
    assert!(!report.items[0].ok);
    assert_eq!(
        report.items[0].error_code.as_deref(),
        Some(code::CHECKSUM_MISMATCH)
    );
    assert!(report.items[1].ok);
    assert!(!fx.layout().model_file(VAD_FILE).exists());
    assert!(fx.layout().model_file(MODEL_FILE).is_file());
    assert!(
        events
            .iter()
            .any(|event| event.index == 2 && event.total == 2)
    );
}

#[test]
fn items_outside_the_check_are_refused() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let mut check = checked(&fx, &fetcher);
    check
        .engines
        .retain(|engine| engine.build == EngineBuild::Gpu);
    let selection = UpdateSelection {
        engines: vec![EngineBuild::Cpu],
        files: vec!["nope".to_string()],
        catalog: false,
    };
    let (report, _) = run_apply(&fx, &fetcher, &check, &selection, &CancellationToken::new());
    assert_eq!(report.items.len(), 2);
    for item in &report.items {
        assert!(!item.ok);
        assert_eq!(item.error_code.as_deref(), Some(code::NOT_IN_CHECK));
    }
}

#[test]
fn the_catalog_is_written_and_recorded() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let mut remote = homedeck_transcribe::catalog::built_in();
    remote.watch.hf_authors.push("someone".to_string());
    let text = serde_json::to_string(&remote).unwrap();
    fetcher.text(CATALOG_URL, &text);
    let check = checked(&fx, &fetcher);
    assert_eq!(check.catalog.state, crate::ItemState::UpdateAvailable);

    let selection = UpdateSelection {
        catalog: true,
        ..Default::default()
    };
    let (report, _) = run_apply(&fx, &fetcher, &check, &selection, &CancellationToken::new());
    assert!(report.items[0].ok, "{report:?}");
    assert_eq!(report.items[0].item, "catalog");
    assert_eq!(
        std::fs::read_to_string(fx.layout().remote_catalog_file()).unwrap(),
        text
    );
    assert_eq!(
        fx.state().remote_catalog_sha256,
        check.catalog.latest_sha256
    );
    assert_eq!(
        checked(&fx, &fetcher).catalog.state,
        crate::ItemState::UpToDate
    );
}

#[test]
fn a_catalog_that_changed_since_the_check_is_refused() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let mut remote = homedeck_transcribe::catalog::built_in();
    remote.watch.hf_authors.push("someone".to_string());
    fetcher.text(CATALOG_URL, &serde_json::to_string(&remote).unwrap());
    let check = checked(&fx, &fetcher);
    remote.watch.hf_authors.push("someone-else".to_string());
    fetcher.text(CATALOG_URL, &serde_json::to_string(&remote).unwrap());
    let selection = UpdateSelection {
        catalog: true,
        ..Default::default()
    };
    let (report, _) = run_apply(&fx, &fetcher, &check, &selection, &CancellationToken::new());
    assert_eq!(
        report.items[0].error_code.as_deref(),
        Some(code::CHECKSUM_MISMATCH)
    );
    assert!(!fx.layout().remote_catalog_file().exists());
}

#[test]
fn an_off_allowlist_url_never_reaches_the_fetcher() {
    let fetcher = FakeFetcher::default();
    fetcher.text("https://huggingface.co.evil.com/x", "{}");
    fetcher.file("http://huggingface.co/x", FakeFile::new(vec![1]));
    assert!(matches!(
        crate::net::get_text(&fetcher, "https://huggingface.co.evil.com/x"),
        Err(crate::UpdateError::HostNotAllowed { .. })
    ));
    assert!(matches!(
        crate::net::open_download(&fetcher, "http://huggingface.co/x", 0),
        Err(crate::UpdateError::HostNotAllowed { .. })
    ));
    assert!(fetcher.requests.lock().unwrap().is_empty());
}
