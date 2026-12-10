use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use homedeck_core::CancellationToken;
use homedeck_transcribe::{EngineBuild, InstalledEngine};

use super::apply_tests::{checked, install_engine_version, only_engine, only_file, run_apply};
use super::*;
use crate::engine_install::{listed_dir, remove_unused_engines};
use crate::rollback::rollback_with;
use crate::{RollbackTarget, code};

const EXECUTABLE: &str = "engine-1/bin/crispasr.exe";

fn world_with_gpu(version: &str, gpu_text: &str) -> FakeFetcher {
    let fetcher = healthy_world(version);
    let gpu = zip_with_executable("crispasr.exe", gpu_text.as_bytes());
    let (_, cpu) = engine_zips(version);
    fetcher.text(RELEASE_URL, &release_json(version, &gpu, &cpu, true));
    fetcher.file(
        &engine_download_url(version, "engine-gpu.zip"),
        FakeFile::new(gpu),
    );
    fetcher
}

fn install_gpu(fx: &Fixture, fetcher: &FakeFetcher) -> crate::ApplyReport {
    let check = checked(fx, fetcher);
    run_apply(
        fx,
        fetcher,
        &check,
        &only_engine(EngineBuild::Gpu),
        &CancellationToken::new(),
    )
    .0
}

fn engine_dir(fx: &Fixture, version: &str) -> std::path::PathBuf {
    fx.layout()
        .engines_dir()
        .join(format!("crispasr-{version}-gpu"))
}

fn read_engine(fx: &Fixture, version: &str) -> String {
    std::fs::read_to_string(engine_dir(fx, version).join(EXECUTABLE)).unwrap()
}

fn engine_folder_names(fx: &Fixture) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(fx.layout().engines_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn smoke_with_switch(fail: Arc<AtomicBool>) -> Fixture {
    Fixture::with_smoke(move |path, _| {
        if fail.load(Ordering::SeqCst) {
            return Err("it does not start".to_string());
        }
        let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
        Ok(text.rsplit(' ').next().unwrap_or_default().to_string())
    })
}

#[test]
fn reinstalling_the_same_version_replaces_the_folder_and_leaves_no_aside_copy() {
    let fx = Fixture::new();
    assert!(install_gpu(&fx, &world_with_gpu("0.9.0", "gpu 0.9.0")).items[0].ok);
    assert_eq!(read_engine(&fx, "0.9.0"), "gpu 0.9.0");

    let report = install_gpu(&fx, &world_with_gpu("0.9.0", "gpu rebuilt 0.9.0"));

    assert!(report.items[0].ok, "{report:?}");
    assert_eq!(read_engine(&fx, "0.9.0"), "gpu rebuilt 0.9.0");
    assert_eq!(engine_folder_names(&fx), vec!["crispasr-0.9.0-gpu"]);
    let state = fx.state();
    assert_eq!(state.engines.len(), 1);
    assert_eq!(state.current[&EngineBuild::Gpu], "0.9.0");
    assert!(
        !state.previous.contains_key(&EngineBuild::Gpu),
        "a version is not its own previous"
    );
}

#[test]
fn a_stale_aside_folder_from_a_crash_is_cleared_before_a_fresh_install() {
    let fx = Fixture::new();
    let stale = fx.layout().engines_dir().join(".crispasr-0.9.0-gpu.old");
    std::fs::create_dir_all(stale.join("leftover")).unwrap();
    std::fs::write(stale.join("leftover/file"), b"half an engine").unwrap();

    let report = install_gpu(&fx, &world_with_gpu("0.9.0", "gpu 0.9.0"));

    assert!(report.items[0].ok, "{report:?}");
    assert!(!stale.exists());
    assert_eq!(engine_folder_names(&fx), vec!["crispasr-0.9.0-gpu"]);
}

#[test]
fn a_stale_aside_folder_does_not_replace_the_installed_engine_on_a_reinstall() {
    let fx = Fixture::new();
    assert!(install_gpu(&fx, &world_with_gpu("0.9.0", "gpu 0.9.0")).items[0].ok);
    let stale = fx.layout().engines_dir().join(".crispasr-0.9.0-gpu.old");
    std::fs::create_dir_all(&stale).unwrap();
    std::fs::write(stale.join("marker"), b"from the crash").unwrap();

    let report = install_gpu(&fx, &world_with_gpu("0.9.0", "gpu second 0.9.0"));

    assert!(report.items[0].ok, "{report:?}");
    assert_eq!(read_engine(&fx, "0.9.0"), "gpu second 0.9.0");
    assert!(!stale.exists());
}

#[test]
fn a_stale_temporary_folder_from_a_crash_is_cleared_before_unpacking() {
    let fx = Fixture::new();
    let stale = fx.layout().engines_dir().join(".crispasr-0.9.0-gpu.tmp");
    std::fs::create_dir_all(&stale).unwrap();
    std::fs::write(stale.join("junk"), b"x").unwrap();

    let report = install_gpu(&fx, &world_with_gpu("0.9.0", "gpu 0.9.0"));

    assert!(report.items[0].ok, "{report:?}");
    assert!(!engine_dir(&fx, "0.9.0").join("junk").exists());
    assert_eq!(engine_folder_names(&fx), vec!["crispasr-0.9.0-gpu"]);
}

#[test]
fn a_reinstall_whose_folder_cannot_take_its_place_puts_the_old_engine_back() {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let fx = Fixture::with_smoke(move |path, _| {
        let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
        if seen.fetch_add(1, Ordering::SeqCst) == 1 {
            let temporary = path
                .ancestors()
                .find(|ancestor| {
                    ancestor
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().ends_with(".tmp"))
                })
                .unwrap();
            std::fs::remove_dir_all(temporary).unwrap();
        }
        Ok(text.rsplit(' ').next().unwrap_or_default().to_string())
    });
    assert!(install_gpu(&fx, &world_with_gpu("0.9.0", "gpu 0.9.0")).items[0].ok);
    let before = fx.state();

    let report = install_gpu(&fx, &world_with_gpu("0.9.0", "gpu second 0.9.0"));

    assert!(!report.items[0].ok);
    assert_eq!(report.items[0].error_code.as_deref(), Some(code::IO));
    assert_eq!(
        read_engine(&fx, "0.9.0"),
        "gpu 0.9.0",
        "the old one is back"
    );
    assert_eq!(engine_folder_names(&fx), vec!["crispasr-0.9.0-gpu"]);
    assert_eq!(fx.state(), before);
}

#[test]
fn a_failed_smoke_test_leaves_the_previous_engine_active_and_untouched() {
    let fail = Arc::new(AtomicBool::new(false));
    let fx = smoke_with_switch(fail.clone());
    install_engine_version(&fx, "0.9.0");
    let before = fx.state();
    fail.store(true, Ordering::SeqCst);

    let fetcher = healthy_world("0.10.0");
    let report = install_gpu(&fx, &fetcher);

    assert_eq!(
        report.items[0].error_code.as_deref(),
        Some(code::SMOKE_TEST_FAILED)
    );
    assert_eq!(fx.state(), before);
    assert_eq!(fx.state().current[&EngineBuild::Gpu], "0.9.0");
    assert_eq!(engine_folder_names(&fx), vec!["crispasr-0.9.0-gpu"]);
    assert_eq!(read_engine(&fx, "0.9.0"), "gpu 0.9.0");
    assert_eq!(
        std::fs::read_dir(fx.layout().downloads_dir())
            .unwrap()
            .count(),
        0,
        "the archive is not kept"
    );
}

#[test]
fn a_failed_smoke_test_on_a_reinstall_leaves_the_same_version_as_it_was() {
    let fail = Arc::new(AtomicBool::new(false));
    let fx = smoke_with_switch(fail.clone());
    assert!(install_gpu(&fx, &world_with_gpu("0.9.0", "gpu 0.9.0")).items[0].ok);
    let before = fx.state();
    fail.store(true, Ordering::SeqCst);

    let report = install_gpu(&fx, &world_with_gpu("0.9.0", "gpu broken 0.9.0"));

    assert_eq!(
        report.items[0].error_code.as_deref(),
        Some(code::SMOKE_TEST_FAILED)
    );
    assert_eq!(read_engine(&fx, "0.9.0"), "gpu 0.9.0");
    assert_eq!(engine_folder_names(&fx), vec!["crispasr-0.9.0-gpu"]);
    assert_eq!(fx.state(), before);
}

#[test]
fn an_engine_that_reports_a_blank_version_is_refused() {
    let fx = Fixture::with_smoke(|_, _| Ok("   ".to_string()));
    let report = install_gpu(&fx, &healthy_world("0.9.0"));
    assert_eq!(
        report.items[0].error_code.as_deref(),
        Some(code::SMOKE_TEST_FAILED)
    );
    assert!(fx.state().engines.is_empty());
}

#[test]
fn a_checksum_mismatch_on_an_update_leaves_the_previous_engine_usable() {
    let fx = Fixture::new();
    install_engine_version(&fx, "0.9.0");
    let before = fx.state();
    let fetcher = healthy_world("0.10.0");
    let check = checked(&fx, &fetcher);
    fetcher.file(
        &engine_download_url("0.10.0", "engine-gpu.zip"),
        FakeFile::new(b"tampered archive".to_vec()),
    );

    let (report, _) = run_apply(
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
    assert_eq!(fx.state(), before);
    assert_eq!(engine_folder_names(&fx), vec!["crispasr-0.9.0-gpu"]);
    assert_eq!(read_engine(&fx, "0.9.0"), "gpu 0.9.0");
    assert_eq!(
        std::fs::read_dir(fx.layout().downloads_dir())
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn a_part_left_by_an_earlier_attempt_with_other_bytes_cannot_get_an_engine_installed() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    std::fs::create_dir_all(fx.layout().downloads_dir()).unwrap();
    let part = fx.layout().downloads_dir().join("engine-gpu.zip.part");
    std::fs::write(&part, b"bytes of some other archive").unwrap();

    let (report, _) = run_apply(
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
    assert!(!part.exists());
    assert!(fx.state().engines.is_empty());
    assert!(engine_folder_names(&fx).is_empty());
}

#[test]
fn a_checksum_mismatch_on_a_file_update_keeps_the_installed_file_byte_for_byte() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    std::fs::create_dir_all(fx.layout().models_dir()).unwrap();
    std::fs::write(fx.layout().model_file(VAD_FILE), b"vad model, version ONE").unwrap();
    let check = checked(&fx, &fetcher);
    fetcher.file(&vad_download_url(), FakeFile::new(b"tampered".to_vec()));
    let state_before = fx.state();

    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_file("vad-test"),
        &CancellationToken::new(),
    );

    assert_eq!(
        report.items[0].error_code.as_deref(),
        Some(code::CHECKSUM_MISMATCH)
    );
    assert_eq!(
        std::fs::read(fx.layout().model_file(VAD_FILE)).unwrap(),
        b"vad model, version ONE"
    );
    assert!(!fx.layout().previous_models_dir().exists());
    assert!(!fx.layout().downloads_dir().join("vad.bin.part").exists());
    assert_eq!(fx.state(), state_before);
}

#[test]
fn a_part_with_other_bytes_cannot_get_a_model_installed() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    std::fs::create_dir_all(fx.layout().downloads_dir()).unwrap();
    std::fs::write(
        fx.layout().downloads_dir().join("m.gguf.part"),
        &b"not the model"[..5],
    )
    .unwrap();

    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_file("m-test"),
        &CancellationToken::new(),
    );

    assert_eq!(
        report.items[0].error_code.as_deref(),
        Some(code::CHECKSUM_MISMATCH)
    );
    assert!(!fx.layout().model_file(MODEL_FILE).exists());
    assert!(fx.state().files.is_empty());
}

#[test]
fn a_release_whose_tag_is_not_a_plain_version_installs_nothing_and_downloads_nothing() {
    for version in [
        "0.9.0/../../evil",
        "..",
        ".",
        "0.9.0%2f..",
        "0.9 0",
        "0.9:0",
    ] {
        let fx = Fixture::new();
        let fetcher = healthy_world("0.9.0");
        let (gpu, cpu) = engine_zips("0.9.0");
        fetcher.text(RELEASE_URL, &release_json(version, &gpu, &cpu, true));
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
            Some(code::BAD_METADATA),
            "{version}"
        );
        assert!(!fx.layout().engines_dir().exists(), "{version}");
        assert!(
            fetcher
                .requests
                .lock()
                .unwrap()
                .iter()
                .all(|(url, _)| !url.contains("/releases/download/")),
            "{version}"
        );
    }
}

#[test]
fn an_asset_missing_from_the_release_is_reported_and_nothing_is_requested() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    std::fs::write(
        fx.layout().local_catalog_file(),
        r#"{"schema_version": 1, "engine": {"github_repo": "acme/engine", "assets": [
            {"os": "windows", "arch": "x86_64", "build": "gpu", "asset": "engine-other.zip", "executable": "crispasr.exe"}
        ]}}"#,
    )
    .unwrap();

    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_engine(EngineBuild::Gpu),
        &CancellationToken::new(),
    );

    assert_eq!(report.items[0].error_code.as_deref(), Some(code::NO_ASSET));
    assert!(
        fetcher
            .download_requests(&engine_download_url("0.9.0", "engine-gpu.zip"))
            .is_empty()
    );
}

#[test]
fn a_corrupt_install_state_is_never_reset_by_an_engine_install() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    std::fs::write(fx.layout().install_state_file(), b"{ not json").unwrap();

    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_engine(EngineBuild::Gpu),
        &CancellationToken::new(),
    );

    assert!(!report.items[0].ok);
    assert_eq!(report.items[0].error_code.as_deref(), Some(code::IO));
    assert_eq!(
        std::fs::read(fx.layout().install_state_file()).unwrap(),
        b"{ not json"
    );
    assert!(
        !engine_dir(&fx, "0.9.0").exists(),
        "an engine the state does not name is not left behind"
    );
}

#[test]
fn a_corrupt_install_state_stops_a_model_install_before_anything_moves() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    std::fs::create_dir_all(fx.layout().models_dir()).unwrap();
    std::fs::write(fx.layout().model_file(VAD_FILE), b"vad model, version ONE").unwrap();
    std::fs::write(fx.layout().install_state_file(), b"\0\0\0").unwrap();

    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_file("vad-test"),
        &CancellationToken::new(),
    );

    assert_eq!(report.items[0].error_code.as_deref(), Some(code::IO));
    assert_eq!(
        std::fs::read(fx.layout().model_file(VAD_FILE)).unwrap(),
        b"vad model, version ONE"
    );
    assert!(!fx.layout().previous_models_dir().exists());
    assert_eq!(
        std::fs::read(fx.layout().install_state_file()).unwrap(),
        b"\0\0\0"
    );
}

#[test]
fn a_corrupt_install_state_fails_a_check_and_a_rollback_with_an_io_error() {
    let fx = Fixture::new();
    std::fs::write(fx.layout().install_state_file(), b"[1, 2").unwrap();

    let check =
        crate::check::check_with(&healthy_world("0.9.0"), &fx.ctx, &CancellationToken::new());
    assert_eq!(check.unwrap_err().code(), code::IO);

    for target in [
        RollbackTarget::Engine {
            build: EngineBuild::Gpu,
        },
        RollbackTarget::File {
            id: "vad-test".to_string(),
        },
    ] {
        assert_eq!(
            rollback_with(&fx.ctx, &target).unwrap_err().code(),
            code::IO
        );
    }
    assert_eq!(
        std::fs::read(fx.layout().install_state_file()).unwrap(),
        b"[1, 2"
    );
}

#[test]
fn a_missing_install_state_is_an_empty_one_for_a_first_install() {
    let fx = Fixture::new();
    assert!(!fx.layout().install_state_file().exists());
    assert!(install_gpu(&fx, &healthy_world("0.9.0")).items[0].ok);
    assert!(fx.layout().install_state_file().is_file());
}

#[test]
fn only_a_folder_directly_under_engines_is_ever_named_by_the_install_state() {
    let fx = Fixture::new();
    let layout = fx.layout();
    assert_eq!(
        listed_dir(layout, "engines/crispasr-0.9.0-gpu"),
        Some(layout.engines_dir().join("crispasr-0.9.0-gpu"))
    );
    for dir in [
        "",
        "engines",
        "engines/",
        "engines/.hidden",
        "engines/../victim",
        "engines/a/b",
        "engines/a/..",
        "../victim/x",
        "other/x",
        "/engines/x",
        "/etc",
    ] {
        assert_eq!(listed_dir(layout, dir), None, "{dir:?}");
    }
}

fn record(version: &str, dir: &str) -> InstalledEngine {
    InstalledEngine {
        build: EngineBuild::Gpu,
        version: version.to_string(),
        dir: dir.to_string(),
        executable: format!("{dir}/crispasr.exe"),
        archive_sha256: "0".repeat(64),
        installed_utc: "2026-12-01T00:00:00Z".to_string(),
    }
}

#[test]
fn a_state_naming_a_folder_outside_engines_never_gets_that_folder_deleted() {
    let fx = Fixture::new();
    let victim = fx.layout().root().join("victim");
    std::fs::create_dir_all(&victim).unwrap();
    std::fs::write(victim.join("precious"), b"keep").unwrap();
    let hidden = fx.layout().engines_dir().join(".hidden");
    std::fs::create_dir_all(&hidden).unwrap();
    let mut state = fx.state();
    state.engines.push(record("0.1.0", "engines/../victim"));
    state.engines.push(record("0.2.0", "../victim"));
    state.engines.push(record("0.3.0", "engines/.hidden"));
    fx.layout().write_install_state(&state).unwrap();

    remove_unused_engines(fx.layout()).unwrap();

    assert!(victim.join("precious").is_file());
    assert!(hidden.is_dir());
    assert!(fx.state().engines.is_empty(), "the entries are forgotten");
}

#[test]
fn unused_engines_are_removed_and_forgotten_but_the_current_and_previous_stay() {
    let fx = Fixture::new();
    install_engine_version(&fx, "0.9.0");
    install_engine_version(&fx, "0.10.0");
    let stray = fx.layout().engines_dir().join("crispasr-0.1.0-gpu");
    std::fs::create_dir_all(&stray).unwrap();
    let unlisted = fx.layout().engines_dir().join("crispasr-hand-made");
    std::fs::create_dir_all(&unlisted).unwrap();
    let mut state = fx.state();
    state
        .engines
        .push(record("0.1.0", "engines/crispasr-0.1.0-gpu"));
    fx.layout().write_install_state(&state).unwrap();

    remove_unused_engines(fx.layout()).unwrap();

    assert!(!stray.exists());
    assert!(unlisted.is_dir(), "a folder the state does not list stays");
    let state = fx.state();
    assert_eq!(state.engines.len(), 2);
    assert!(engine_dir(&fx, "0.9.0").is_dir() && engine_dir(&fx, "0.10.0").is_dir());
}

#[test]
fn an_engine_installed_after_a_rollback_keeps_the_version_rolled_back_to() {
    let fx = Fixture::new();
    install_engine_version(&fx, "0.9.0");
    install_engine_version(&fx, "0.10.0");
    rollback_with(
        &fx.ctx,
        &RollbackTarget::Engine {
            build: EngineBuild::Gpu,
        },
    )
    .unwrap();
    assert_eq!(fx.state().current[&EngineBuild::Gpu], "0.9.0");

    install_engine_version(&fx, "0.11.0");

    let state = fx.state();
    assert_eq!(state.current[&EngineBuild::Gpu], "0.11.0");
    assert_eq!(state.previous[&EngineBuild::Gpu], "0.9.0");
    assert!(!engine_dir(&fx, "0.10.0").exists());
    assert!(engine_dir(&fx, "0.9.0").is_dir());
}

#[test]
fn a_reinstall_whose_state_cannot_be_written_keeps_the_old_engine() {
    let state_file: Arc<std::sync::Mutex<Option<std::path::PathBuf>>> = Arc::default();
    let corrupt = Arc::new(AtomicBool::new(false));
    let fx = {
        let state_file = Arc::clone(&state_file);
        let corrupt = Arc::clone(&corrupt);
        Fixture::with_smoke(move |path, _| {
            if corrupt.load(Ordering::SeqCst)
                && let Some(file) = state_file.lock().unwrap().as_ref()
            {
                std::fs::write(file, b"{ not json").unwrap();
            }
            let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
            Ok(text.rsplit(' ').next().unwrap_or_default().to_string())
        })
    };
    *state_file.lock().unwrap() = Some(fx.layout().install_state_file());
    assert!(install_gpu(&fx, &world_with_gpu("0.9.0", "gpu 0.9.0")).items[0].ok);

    corrupt.store(true, Ordering::SeqCst);
    let report = install_gpu(&fx, &world_with_gpu("0.9.0", "gpu rebuilt 0.9.0"));

    assert!(!report.items[0].ok, "{report:?}");
    assert_eq!(read_engine(&fx, "0.9.0"), "gpu 0.9.0");
    assert_eq!(engine_folder_names(&fx), vec!["crispasr-0.9.0-gpu"]);
}
