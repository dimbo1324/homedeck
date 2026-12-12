//! Runs the check against this repository, apart from the synthetic-fixture tests: a
//! failure here means the workspace violates invariant I1; a failure in
//! `tests`/`bypass_tests` means the analyzer itself is wrong.

use super::*;

fn workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(std::path::Path::parent)
        .expect("xtask lives two levels below the workspace root")
        .to_path_buf()
}

/// The guard is only worth having if it runs against reality — a check that only
/// ever sees synthetic input proves nothing about this repository.
#[test]
fn the_real_workspace_passes_its_own_check() {
    check(&workspace_root()).expect("the workspace must satisfy invariant I1");
}

/// Every exception exists in the real tree under the names the check holds them to, so a
/// rename of either crate cannot leave the check naming a crate that is gone.
#[test]
fn every_named_exception_exists_in_the_workspace() {
    let manifests = workspace_manifests(&workspace_root()).expect("the workspace lists members");
    let names: Vec<String> = manifests
        .iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .filter_map(|text| package_name(&text))
        .collect();
    for client in CLIENT_CRATES {
        assert!(
            names.iter().any(|name| name == client),
            "{client} is not a workspace member: {names:?}"
        );
    }
}

/// The positive half of the bypass tests: the same check that refuses a planted
/// violation still passes on the real tree, so a tightening that refused everything
/// could not pass unnoticed.
#[test]
fn the_real_workspace_is_clean() {
    check(&workspace_root()).expect("the workspace must satisfy its own isolation rule");
}

/// The lock of this repository holds no libSQL, which is what keeps one SQLite in the binary.
#[test]
fn the_real_lock_holds_no_libsql() {
    assert_eq!(
        forbidden_locked_packages(&workspace_root()).expect("the lock parses"),
        Vec::<String>::new()
    );
}
