use std::collections::HashSet;

use super::*;

/// The denylist is part of the mechanism that holds invariant I1; a duplicate is a sign
/// the list was not read as data.
#[test]
fn the_network_crate_list_names_each_crate_once() {
    let unique: HashSet<&&str> = NETWORK_CRATES.iter().collect();
    assert_eq!(
        unique.len(),
        NETWORK_CRATES.len(),
        "a crate is listed twice in NETWORK_CRATES"
    );
}

/// The exceptions and the crates allowed to reach them are rules too: unique, and
/// disjoint, so no front end is also a client holder by accident.
#[test]
fn the_exception_lists_are_unique_and_disjoint() {
    let clients: HashSet<&&str> = CLIENT_CRATES.iter().collect();
    assert_eq!(clients.len(), CLIENT_CRATES.len(), "{CLIENT_CRATES:?}");
    let dependents: HashSet<&&str> = ALLOWED_CLIENT_DEPENDENTS.iter().collect();
    assert_eq!(
        dependents.len(),
        ALLOWED_CLIENT_DEPENDENTS.len(),
        "{ALLOWED_CLIENT_DEPENDENTS:?}"
    );
    assert!(clients.is_disjoint(&dependents));
    assert!(CLIENT_CRATES.contains(&"homedeck-ai-api"));
    assert!(CLIENT_CRATES.contains(&"homedeck-transcribe-updates"));
    assert!(CLIENT_CRATES.contains(&"homedeck-telegram"));
}

/// MTProto is raw TCP: the HTTP names do not see it, so the library and the runtime are
/// named themselves.
#[test]
fn the_telegram_library_and_the_runtime_are_listed() {
    for name in [
        "grammers-client",
        "grammers-mtsender",
        "grammers-mtproto",
        "tokio",
    ] {
        assert!(NETWORK_CRATES.contains(&name), "{name} is missing");
    }
}

/// `libsqlite3-sys` is what `rusqlite` bundles and is fine; the libSQL family is not.
#[test]
fn only_the_libsql_family_is_forbidden_in_the_lock() {
    for name in ["libsql", "libsql-sys", "libsql-ffi"] {
        assert!(is_forbidden_package(name), "{name}");
    }
    for name in ["libsqlite3-sys", "rusqlite", "libsqlx", "sql"] {
        assert!(!is_forbidden_package(name), "{name}");
    }
}

/// And the list is not empty, so the check above cannot pass vacuously.
#[test]
fn the_network_crate_list_is_not_empty() {
    assert!(NETWORK_CRATES.len() > 5, "{NETWORK_CRATES:?}");
    assert!(
        NETWORK_CRATES.contains(&"ureq"),
        "the one we ship must be listed"
    );
}
