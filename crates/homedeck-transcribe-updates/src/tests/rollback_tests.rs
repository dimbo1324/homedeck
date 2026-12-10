use homedeck_core::CancellationToken;
use homedeck_transcribe::EngineBuild;

use super::apply_tests::{checked, install_engine_version, only_file, run_apply};
use super::*;
use crate::rollback::rollback_with;
use crate::{RollbackTarget, code};

fn engine(build: EngineBuild) -> RollbackTarget {
    RollbackTarget::Engine { build }
}

fn file(id: &str) -> RollbackTarget {
    RollbackTarget::File { id: id.to_string() }
}

#[test]
fn an_engine_rolls_back_and_forward_again() {
    let fx = Fixture::new();
    install_engine_version(&fx, "0.9.0");
    install_engine_version(&fx, "0.10.0");

    rollback_with(&fx.ctx, &engine(EngineBuild::Gpu)).unwrap();
    let state = fx.state();
    assert_eq!(state.current[&EngineBuild::Gpu], "0.9.0");
    assert_eq!(state.previous[&EngineBuild::Gpu], "0.10.0");
    assert_eq!(state.engines.len(), 2);

    rollback_with(&fx.ctx, &engine(EngineBuild::Gpu)).unwrap();
    let state = fx.state();
    assert_eq!(state.current[&EngineBuild::Gpu], "0.10.0");
    assert_eq!(state.previous[&EngineBuild::Gpu], "0.9.0");
}

#[test]
fn an_engine_with_nothing_kept_has_nothing_to_roll_back() {
    let fx = Fixture::new();
    let error = rollback_with(&fx.ctx, &engine(EngineBuild::Gpu)).unwrap_err();
    assert_eq!(error.code(), code::NOTHING_TO_ROLL_BACK);

    install_engine_version(&fx, "0.9.0");
    let error = rollback_with(&fx.ctx, &engine(EngineBuild::Gpu)).unwrap_err();
    assert_eq!(error.code(), code::NOTHING_TO_ROLL_BACK);

    install_engine_version(&fx, "0.10.0");
    std::fs::remove_dir_all(fx.layout().engines_dir().join("crispasr-0.9.0-gpu")).unwrap();
    let error = rollback_with(&fx.ctx, &engine(EngineBuild::Gpu)).unwrap_err();
    assert_eq!(error.code(), code::NOTHING_TO_ROLL_BACK);
    assert_eq!(fx.state().current[&EngineBuild::Gpu], "0.10.0");
}

#[test]
fn a_file_swaps_with_its_previous_copy_both_ways() {
    let fx = Fixture::new();
    let fetcher = healthy_world("0.9.0");
    let old: &[u8] = b"vad model, version ONE";
    std::fs::create_dir_all(fx.layout().models_dir()).unwrap();
    std::fs::write(fx.layout().model_file(VAD_FILE), old).unwrap();
    let check = checked(&fx, &fetcher);
    let (report, _) = run_apply(
        &fx,
        &fetcher,
        &check,
        &only_file("vad-test"),
        &CancellationToken::new(),
    );
    assert!(report.items[0].ok);

    rollback_with(&fx.ctx, &file("vad-test")).unwrap();
    assert_eq!(
        std::fs::read(fx.layout().model_file(VAD_FILE)).unwrap(),
        old
    );
    assert_eq!(
        std::fs::read(fx.layout().previous_models_dir().join(VAD_FILE)).unwrap(),
        VAD_BYTES
    );
    let entry = &fx.state().files[VAD_FILE];
    assert_eq!(entry.sha256, sha_of(old));
    assert_eq!(entry.size_bytes, old.len() as u64);
    assert_eq!(
        entry.previous_sha256.as_deref(),
        Some(sha_of(VAD_BYTES).as_str())
    );
    assert!(entry.revision.is_none());

    rollback_with(&fx.ctx, &file("vad-test")).unwrap();
    assert_eq!(
        std::fs::read(fx.layout().model_file(VAD_FILE)).unwrap(),
        VAD_BYTES
    );
    let entry = &fx.state().files[VAD_FILE];
    assert_eq!(entry.sha256, sha_of(VAD_BYTES));
    assert_eq!(entry.previous_sha256.as_deref(), Some(sha_of(old).as_str()));
    let swap_files: Vec<_> = std::fs::read_dir(fx.layout().previous_models_dir())
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".swap"))
        .collect();
    assert!(swap_files.is_empty());
}

#[test]
fn a_file_with_no_previous_copy_has_nothing_to_roll_back() {
    let fx = Fixture::new();
    let error = rollback_with(&fx.ctx, &file("vad-test")).unwrap_err();
    assert_eq!(error.code(), code::NOTHING_TO_ROLL_BACK);
    let error = rollback_with(&fx.ctx, &file("not-in-the-catalog")).unwrap_err();
    assert_eq!(error.code(), code::NOTHING_TO_ROLL_BACK);

    let fetcher = healthy_world("0.9.0");
    let check = checked(&fx, &fetcher);
    run_apply(
        &fx,
        &fetcher,
        &check,
        &only_file("vad-test"),
        &CancellationToken::new(),
    );
    let error = rollback_with(&fx.ctx, &file("vad-test")).unwrap_err();
    assert_eq!(error.code(), code::NOTHING_TO_ROLL_BACK);
    assert_eq!(
        std::fs::read(fx.layout().model_file(VAD_FILE)).unwrap(),
        VAD_BYTES
    );
}
