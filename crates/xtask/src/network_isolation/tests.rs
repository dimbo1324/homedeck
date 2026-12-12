use super::*;

/// Writes the workspace root's own manifest, which is where the `homedeck-ai`
/// default-features decision has to live (a member cannot override it).
fn write_root_manifest(root: &Path, ai_declaration: &str) {
    std::fs::write(
        root.join("Cargo.toml"),
        format!(
            "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.dependencies]\n{ai_declaration}\n"
        ),
    )
    .unwrap();
}

/// A root manifest for a fixture that has nothing to say about `homedeck-ai`.
/// Discovery reads `workspace.members`, so every fixture needs one.
fn write_bare_root_manifest(root: &Path) {
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\"]\n",
    )
    .unwrap();
}

#[test]
fn a_front_end_may_depend_on_the_api_crate() {
    // Owner decision 2026-09-12: S13's API path ships, so the front ends reach it.
    // This was a refusal until that date, and the test that asserted the refusal is
    // what this replaces — the rule changed, so the test changed with it rather than
    // being left to fail.
    let root = scratch_workspace("front-end-may-depend");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-cli",
        "[dependencies]
homedeck-ai-api = { workspace = true }
",
    );
    write_crate(
        &root,
        "homedeck-desktop",
        "[dependencies]
homedeck-ai-api = { workspace = true }
",
    );

    assert!(check(&root).is_ok(), "{:?}", check(&root));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_front_end_may_depend_on_the_updates_crate() {
    let root = scratch_workspace("front-end-may-depend-on-updates");
    write_bare_root_manifest(&root);
    for front_end in ["homedeck-cli", "homedeck-desktop"] {
        write_crate(
            &root,
            front_end,
            "[dependencies]
homedeck-transcribe-updates = { workspace = true }
",
        );
    }

    assert!(check(&root).is_ok(), "{:?}", check(&root));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_domain_crate_may_not_depend_on_the_updates_crate() {
    let root = scratch_workspace("transcribe-may-not-depend-on-updates");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-transcribe",
        "[dependencies]
homedeck-transcribe-updates = { workspace = true }
",
    );

    let error = check(&root).unwrap_err();
    assert!(
        error.contains("homedeck-transcribe depends on homedeck-transcribe-updates"),
        "{error}"
    );
    assert!(
        error.contains("homedeck-cli and homedeck-desktop"),
        "the message must name who may: {error}"
    );
    assert!(error.contains("docs/__arch__/open-questions.md"), "{error}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_updates_crate_itself_may_declare_the_client() {
    let root = scratch_workspace("updates-declares-client");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-transcribe-updates",
        "[dependencies]
ureq = { workspace = true }
rustls-native-certs = { workspace = true }
",
    );

    assert!(check(&root).is_ok(), "{:?}", check(&root));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_domain_crate_may_not_depend_on_the_api_crate() {
    // The half of the rule that still refuses. A transport reachable from the engine
    // would sit underneath every export, where no user action gates it — which is
    // the thing "only on an explicit user action" is supposed to mean.
    let root = scratch_workspace("engine-may-not-depend");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-engine",
        "[dependencies]
homedeck-ai-api = { workspace = true }
",
    );

    let error = check(&root).unwrap_err();
    assert!(
        error.contains("homedeck-engine depends on homedeck-ai-api"),
        "{error}"
    );
    assert!(error.contains("HTTP client"), "{error}");
    assert!(
        error.contains("homedeck-cli and homedeck-desktop"),
        "the message must name who may: {error}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_api_crate_itself_may_declare_the_client() {
    // Being the exception is the whole point; a check that refused it would refuse
    // the product.
    let root = scratch_workspace("exception-declares-client");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-ai-api",
        "[dependencies]
ureq = { workspace = true }
keyring = { workspace = true }
",
    );

    assert!(check(&root).is_ok(), "{:?}", check(&root));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_offline_ai_crate_is_an_ordinary_dependency_now() {
    // Since the API path moved out, `homedeck-ai` carries no transport at all, so
    // depending on it needs no feature discipline and no special case in this check.
    let root = scratch_workspace("ai-offline-ordinary");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-cli",
        "[dependencies]\nhomedeck-ai = { workspace = true }\n",
    );

    assert!(check(&root).is_ok());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_front_end_taking_only_the_offline_handoff_is_accepted() {
    let root = scratch_workspace("ai-handoff-only");
    write_root_manifest(
        &root,
        "homedeck-ai = { path = \"c\", default-features = false }",
    );
    write_crate(
        &root,
        "homedeck-cli",
        "[dependencies]\nhomedeck-ai = { workspace = true }\n",
    );

    assert!(check(&root).is_ok());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn dependency_names_are_read_from_every_dependency_table() {
    let manifest = r#"
[package]
name = "example"
reqwest = "not a dependency, this is the package table"

[dependencies]
serde = "1"
ureq = { version = "3", features = ["rustls"] }

[dev-dependencies]
tempfile = "3"

[target.'cfg(windows)'.dependencies]
windows-sys = "0.61"
"#;
    let names = declared_dependencies(manifest);
    assert!(names.contains(&"serde".to_string()));
    assert!(names.contains(&"ureq".to_string()));
    assert!(names.contains(&"tempfile".to_string()));
    assert!(names.contains(&"windows-sys".to_string()));
    // The key in `[package]` must not be mistaken for a dependency.
    assert_eq!(names.iter().filter(|n| *n == "reqwest").count(), 0);
}

#[test]
fn comments_and_blank_lines_are_ignored() {
    let manifest = "[dependencies]\n# reqwest = \"0.13\"\n\nserde = \"1\"\n";
    assert_eq!(declared_dependencies(manifest), vec!["serde".to_string()]);
}

/// Build a throwaway workspace tree. `xtask` is deliberately dependency-free (its
/// own manifest says so), so this uses the process id rather than `tempfile`.
fn scratch_workspace(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("homedeck-i1-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("crates")).unwrap();
    root
}

/// Writes one member, with the `[package] name` the check now reads its identity
/// from — the directory name is no longer what decides it.
fn write_crate(root: &Path, name: &str, manifest: &str) {
    let dir = root.join("crates").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.0.0\"\n\n{manifest}"),
    )
    .unwrap();
}

#[test]
fn a_network_client_in_an_ordinary_crate_fails_the_check() {
    // The guard is worthless unless it actually fires. Planting the dependency in
    // the real repository cannot prove this: `reqwest` drags in a tree that fails
    // the licence step first, so the gate dies before reaching here.
    let root = scratch_workspace("offender");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-scanner",
        "[dependencies]\nreqwest = \"0.13\"\n",
    );

    let error = check(&root).unwrap_err();
    assert!(
        error.contains("homedeck-scanner depends on reqwest"),
        "{error}"
    );
    assert!(error.contains("invariant I1"), "{error}");

    let _ = std::fs::remove_dir_all(&root);
}

/// Two crates are exempt and the exemption is not transferable. The risk is a third
/// crate quietly taking the same liberty because the others have it.
#[test]
fn only_the_named_crates_may_declare_a_client() {
    let root = scratch_workspace("named-exemptions-only");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-ai-api",
        "[dependencies]
ureq = \"3\"
",
    );
    write_crate(
        &root,
        "homedeck-transcribe-updates",
        "[dependencies]
ureq = \"3\"
",
    );
    write_crate(
        &root,
        "homedeck-transcribe",
        "[dependencies]
ureq = \"3\"
",
    );
    write_crate(
        &root,
        "homedeck-ai",
        "[dependencies]
ureq = \"3\"
",
    );
    write_crate(
        &root,
        "homedeck-core",
        "[dependencies]
serde = \"1\"
",
    );

    let error = check(&root).unwrap_err();
    assert!(error.contains("homedeck-ai depends on ureq"), "{error}");
    assert!(
        !error.contains("homedeck-ai-api depends on ureq"),
        "the exception must not be reported as an offender: {error}"
    );
    assert!(
        !error.contains("homedeck-transcribe-updates depends on ureq"),
        "the exception must not be reported as an offender: {error}"
    );
    assert!(
        error.contains("homedeck-transcribe depends on ureq"),
        "{error}"
    );

    let _ = std::fs::remove_dir_all(&root);
}

/// `exclude` subtracts from the glob, as it does for cargo. This is the bug that
/// appeared the moment `homedeck-ai-api` was moved out: `crates/*` still swept it up,
/// so the check reported the product violating I1 because of a crate the product does
/// not build.
#[test]
fn an_excluded_directory_is_not_treated_as_a_member() {
    let root = scratch_workspace("excluded-member");
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]
members = [\"crates/*\"]
exclude = [\"crates/outsider\"]
",
    )
    .unwrap();
    write_crate(
        &root,
        "homedeck-core",
        "[dependencies]
serde = \"1\"
",
    );
    // Would fail the check if it were treated as a member.
    write_crate(
        &root,
        "outsider",
        "[dependencies]
ureq = \"3\"
",
    );

    assert!(check(&root).is_ok(), "{:?}", check(&root));

    let _ = std::fs::remove_dir_all(&root);
}

/// And the exclusion is not a blanket amnesty: remove the entry and the same crate is
/// caught, so the test above is passing for the right reason.
#[test]
fn the_same_crate_without_the_exclusion_is_caught() {
    let root = scratch_workspace("excluded-member-control");
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]
members = [\"crates/*\"]
",
    )
    .unwrap();
    write_crate(
        &root,
        "homedeck-core",
        "[dependencies]
serde = \"1\"
",
    );
    write_crate(
        &root,
        "outsider",
        "[dependencies]
ureq = \"3\"
",
    );

    let error = check(&root).unwrap_err();
    assert!(error.contains("outsider depends on ureq"), "{error}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn every_listed_client_is_detected() {
    // A denylist that silently stopped matching an entry would be worse than none.
    //
    // This wrote no root manifest until 2026-09-12, so `workspace_manifests` failed
    // and `check` returned `Err` before reading a single dependency: the assertion
    // held for every entry in the list, and would have held just as well for an
    // empty or misspelled one. Found while rewriting the rule around it.
    for client in NETWORK_CRATES {
        let root = scratch_workspace(client);
        write_bare_root_manifest(&root);
        write_crate(
            &root,
            "homedeck-core",
            &format!("[dependencies]\n{client} = \"1\"\n"),
        );
        let error = check(&root).unwrap_err();
        assert!(
            error.contains(&format!("homedeck-core depends on {client}")),
            "{client} was not detected: {error}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn no_member_but_a_front_end_may_take_either_client_crate() {
    let members = [
        "homedeck-core",
        "homedeck-engine",
        "homedeck-transcribe",
        "homedeck-ai",
        "homedeck-system",
        "xtask",
    ];
    for client in CLIENT_CRATES {
        for member in members {
            let root = scratch_workspace(&format!("{member}-takes-{client}"));
            write_bare_root_manifest(&root);
            write_crate(
                &root,
                member,
                &format!("[dependencies]\n{client} = {{ workspace = true }}\n"),
            );
            let error = check(&root).unwrap_err();
            assert!(
                error.contains(&format!("{member} depends on {client}")),
                "{member} -> {client}: {error}"
            );
            let _ = std::fs::remove_dir_all(&root);
        }
    }
}

#[test]
fn the_two_client_crates_may_not_depend_on_each_other() {
    let root = scratch_workspace("clients-on-each-other");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-ai-api",
        "[dependencies]\nhomedeck-transcribe-updates = { workspace = true }\n",
    );
    write_crate(
        &root,
        "homedeck-transcribe-updates",
        "[dependencies]\nhomedeck-ai-api = { workspace = true }\n",
    );
    let error = check(&root).unwrap_err();
    assert!(
        error.contains("homedeck-ai-api depends on homedeck-transcribe-updates"),
        "{error}"
    );
    assert!(
        error.contains("homedeck-transcribe-updates depends on homedeck-ai-api"),
        "{error}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_front_end_may_not_declare_a_network_client_itself() {
    for front_end in ["homedeck-cli", "homedeck-desktop"] {
        for client in ["ureq", "reqwest"] {
            let root = scratch_workspace(&format!("{front_end}-declares-{client}"));
            write_bare_root_manifest(&root);
            write_crate(
                &root,
                front_end,
                &format!("[dependencies]\n{client} = \"1\"\n"),
            );
            let error = check(&root).unwrap_err();
            assert!(
                error.contains(&format!("{front_end} depends on {client}")),
                "{error}"
            );
            let _ = std::fs::remove_dir_all(&root);
        }
    }
}

#[test]
fn a_client_crate_reached_through_any_dependency_table_is_refused() {
    let tables = [
        (
            "dev",
            "[dev-dependencies]\nhomedeck-transcribe-updates = { workspace = true }\n",
        ),
        (
            "build",
            "[build-dependencies]\nhomedeck-transcribe-updates = { workspace = true }\n",
        ),
        (
            "target",
            "[target.'cfg(windows)'.dependencies]\nhomedeck-transcribe-updates = { workspace = true }\n",
        ),
        (
            "table",
            "[dependencies.homedeck-transcribe-updates]\nworkspace = true\n",
        ),
        (
            "renamed-feature",
            "[dependencies]\nhomedeck-transcribe-updates = { workspace = true, optional = true }\n",
        ),
    ];
    for (name, manifest) in tables {
        let root = scratch_workspace(&format!("updates-through-{name}"));
        write_bare_root_manifest(&root);
        write_crate(&root, "homedeck-engine", manifest);
        let error = check(&root).unwrap_err();
        assert!(
            error.contains("homedeck-engine depends on homedeck-transcribe-updates"),
            "{name}: {error}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn every_offender_is_named_in_one_failure() {
    let root = scratch_workspace("several-offenders");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-scanner",
        "[dependencies]\nreqwest = \"1\"\n",
    );
    write_crate(
        &root,
        "homedeck-transcribe",
        "[dependencies]\nhomedeck-transcribe-updates = { workspace = true }\n",
    );
    write_crate(
        &root,
        "homedeck-ai",
        "[dependencies]\nhomedeck-ai-api = { workspace = true }\n",
    );
    let error = check(&root).unwrap_err();
    for expected in [
        "homedeck-scanner depends on reqwest",
        "homedeck-transcribe depends on homedeck-transcribe-updates",
        "homedeck-ai depends on homedeck-ai-api",
    ] {
        assert!(error.contains(expected), "{expected}: {error}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_front_ends_may_take_both_clients_and_the_offline_transcription_crate() {
    let root = scratch_workspace("front-ends-take-everything-allowed");
    write_bare_root_manifest(&root);
    for front_end in ["homedeck-cli", "homedeck-desktop"] {
        write_crate(
            &root,
            front_end,
            "[dependencies]
homedeck-ai-api = { workspace = true }
homedeck-transcribe = { workspace = true }
homedeck-transcribe-updates = { workspace = true }
",
        );
    }
    assert!(check(&root).is_ok(), "{:?}", check(&root));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_unreadable_member_manifest_fails_the_check_instead_of_passing_it() {
    let root = scratch_workspace("unreadable-member");
    write_bare_root_manifest(&root);
    std::fs::create_dir_all(root.join("crates").join("homedeck-broken")).unwrap();
    std::fs::write(
        root.join("crates")
            .join("homedeck-broken")
            .join("Cargo.toml"),
        [0xff, 0xfe, 0xfd],
    )
    .unwrap();
    assert!(check(&root).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_telegram_crate_may_declare_the_library_and_the_runtime() {
    let root = scratch_workspace("telegram-declares-grammers");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-telegram",
        "[dependencies]\ngrammers-client = \"=0.12.0\"\ntokio = \"1\"\n",
    );
    assert!(check(&root).is_ok(), "{:?}", check(&root));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_domain_crate_declaring_the_telegram_library_fails_the_check() {
    for dependency in [
        "grammers-client",
        "grammers-mtsender",
        "grammers-mtproto",
        "tokio",
    ] {
        let root = scratch_workspace(&format!("domain-declares-{dependency}"));
        write_bare_root_manifest(&root);
        write_crate(
            &root,
            "homedeck-chats",
            &format!("[dependencies]\n{dependency} = \"1\"\n"),
        );
        let error = check(&root).unwrap_err();
        assert!(
            error.contains(&format!("homedeck-chats depends on {dependency}")),
            "{error}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn only_the_front_ends_may_depend_on_the_telegram_crate() {
    let root = scratch_workspace("front-ends-take-telegram");
    write_bare_root_manifest(&root);
    for front_end in ["homedeck-cli", "homedeck-desktop"] {
        write_crate(
            &root,
            front_end,
            "[dependencies]\nhomedeck-telegram = { workspace = true }\n",
        );
    }
    assert!(check(&root).is_ok(), "{:?}", check(&root));
    let _ = std::fs::remove_dir_all(&root);

    for member in ["homedeck-knowledge", "homedeck-chats", "homedeck-engine"] {
        let root = scratch_workspace(&format!("{member}-takes-telegram"));
        write_bare_root_manifest(&root);
        write_crate(
            &root,
            member,
            "[dependencies]\nhomedeck-telegram = { workspace = true }\n",
        );
        let error = check(&root).unwrap_err();
        assert!(
            error.contains(&format!("{member} depends on homedeck-telegram")),
            "{error}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn the_telegram_crate_may_not_take_another_client_crate() {
    let root = scratch_workspace("telegram-takes-ai-api");
    write_bare_root_manifest(&root);
    write_crate(
        &root,
        "homedeck-telegram",
        "[dependencies]\nhomedeck-ai-api = { workspace = true }\n",
    );
    let error = check(&root).unwrap_err();
    assert!(
        error.contains("homedeck-telegram depends on homedeck-ai-api"),
        "{error}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn write_lock(root: &Path, packages: &[&str]) {
    let text: String = packages
        .iter()
        .map(|name| format!("[[package]]\nname = \"{name}\"\nversion = \"1.0.0\"\n\n"))
        .collect();
    std::fs::write(root.join("Cargo.lock"), format!("version = 4\n\n{text}")).unwrap();
}

#[test]
fn a_lock_holding_libsql_fails_the_check() {
    let root = scratch_workspace("lock-with-libsql");
    write_bare_root_manifest(&root);
    write_crate(&root, "homedeck-core", "[dependencies]\n");
    write_lock(&root, &["serde", "libsql", "libsqlite3-sys"]);
    let error = check(&root).unwrap_err();
    assert!(error.contains("Cargo.lock holds libsql"), "{error}");
    assert!(!error.contains("libsqlite3-sys"), "{error}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_lock_with_only_the_bundled_sqlite_passes() {
    let root = scratch_workspace("lock-without-libsql");
    write_bare_root_manifest(&root);
    write_crate(&root, "homedeck-core", "[dependencies]\n");
    write_lock(&root, &["serde", "rusqlite", "libsqlite3-sys"]);
    assert!(check(&root).is_ok(), "{:?}", check(&root));
    let _ = std::fs::remove_dir_all(&root);
}
