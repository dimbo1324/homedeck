//! Enforces invariant I1: `homedeck-ai-api`, `homedeck-transcribe-updates` and
//! `homedeck-telegram` are the only crates allowed to reach the network, and only the two
//! front ends may depend on them. It also keeps `libsql` out of `Cargo.lock` (see below).
//!
//! The invariant already existed as a written rule. A rule everyone has to remember is
//! a rule that eventually gets forgotten by whoever adds a dependency in a hurry, and
//! this particular lapse would be invisible — a crate gaining an HTTP client changes no
//! behaviour until the day it makes a request. So the build checks it, the same way the
//! desktop enforces filesystem isolation with capabilities rather than with a convention.
//!
//! The check reads manifests, not code. That is the right layer: a crate cannot make an
//! HTTP request without declaring a client as a dependency, and a manifest is
//! unambiguous where a source grep would drown in comments, doc examples, and the word
//! "http" appearing in a URL.

use std::path::Path;

/// The crates that hold an HTTP client — invariant I1's named exceptions.
///
/// `homedeck-ai-api` is stage S13's API path, with the OS credential store. It was outside
/// the workspace entirely between 2026-09-06 and 2026-09-12 (Q41), which let this check
/// state something stronger than the invariant ever did: no exception at all. Owner
/// decision 2026-09-12 finished the stage instead of deleting it, so the exception is
/// back — but it is *named*, and the two rules below are what keep "named" from decaying
/// into "wherever somebody needed a request".
///
/// `homedeck-transcribe-updates` is the second (owner decision 2026-12-10, Q68): the
/// transcription module's engine, model and catalog updates, on a button, to an allowlist
/// of hosts.
///
/// `homedeck-telegram` is the third (owner decision 2026-12-11, Q69 D2): the Telegram
/// collector, which speaks MTProto over raw TCP — none of the HTTP names below would reveal
/// it, hence `grammers-*` and `tokio` there — and which, unlike the other two, runs in the
/// background after a sign-in and never writes to Telegram (invariant I11). A fourth name
/// here is an owner decision, not a build fix.
const CLIENT_CRATES: &[&str] = &[
    "homedeck-ai-api",
    "homedeck-transcribe-updates",
    "homedeck-telegram",
];

/// The crates allowed to depend on any of [`CLIENT_CRATES`].
///
/// The front ends, and nothing else. This is the half of the rule that matters most now
/// that the transport is back in the product: a client reachable from `homedeck-engine`
/// or any domain crate would sit *underneath* the pipeline, where every export passes
/// through it and no user action gates it. Keeping it above the engine is what makes
/// "only on an explicit user action" a property of the dependency graph rather than a
/// promise in a doc comment.
///
/// Adding a name here is an owner decision, not a build fix.
const ALLOWED_CLIENT_DEPENDENTS: &[&str] = &["homedeck-cli", "homedeck-desktop"];

/// Dependencies that can perform network I/O.
///
/// Deliberately a denylist of known clients rather than an attempt at completeness: it
/// catches the realistic mistake — somebody reaching for the crate they always reach for
/// — without pretending to prove a negative. `git2` is absent on purpose: S4 pins it to
/// `default-features = false` precisely to exclude its network features, and that
/// narrowing is verified by the manifest it already lives in.
const NETWORK_CRATES: &[&str] = &[
    // The client `homedeck-ai` itself uses. Its absence here was a real hole: the one
    // transport already proven to build in this workspace — the one a developer would
    // copy from the crate next door — was the one the check could not see.
    "ureq",
    "reqwest",
    "hyper",
    "isahc",
    "surf",
    "attohttpc",
    "curl",
    "tonic",
    "actix-web",
    "axum",
    "warp",
    "tiny_http",
    // MTProto goes over raw TCP, which none of the HTTP names above would reveal.
    "grammers-client",
    "grammers-mtsender",
    "grammers-mtproto",
    // An async runtime with sockets: in this workspace only a client crate may declare it.
    "tokio",
];

/// Packages `Cargo.lock` must not hold. `grammers-session`'s default feature brings `libsql`,
/// and a binary that links both `libsql` and our bundled `rusqlite` does not link on Windows
/// (spike, 2026-12-11); `grammers-client` is therefore declared with `default-features =
/// false`, and this is what notices if that is ever undone. `libsqlite3-sys`, the SQLite
/// `rusqlite` bundles, is a different package and is not matched.
fn is_forbidden_package(name: &str) -> bool {
    name == "libsql" || name.starts_with("libsql-")
}

/// The forbidden packages found in `Cargo.lock`; a tree without one is not an error here.
fn forbidden_locked_packages(root: &Path) -> Result<Vec<String>, String> {
    let path = root.join("Cargo.lock");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(Vec::new());
    };
    let parsed = text
        .parse::<toml::Table>()
        .map_err(|error| format!("could not parse {}: {error}", path.display()))?;
    Ok(parsed
        .get("package")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|package| package.get("name")?.as_str())
        .filter(|name| is_forbidden_package(name))
        .map(str::to_string)
        .collect())
}

/// Check every workspace manifest, naming each crate that declares a network client.
pub(crate) fn check(root: &Path) -> Result<(), String> {
    let mut offenders: Vec<String> = Vec::new();

    for manifest in workspace_manifests(root)? {
        let text = std::fs::read_to_string(&manifest)
            .map_err(|error| format!("could not read {}: {error}", manifest.display()))?;
        let Some(package) = package_name(&text) else {
            continue;
        };

        for dependency in declared_dependencies(&text) {
            // An exception declares its client openly; that is what being an exception
            // means. Every other crate is held to the rule as it always was.
            if NETWORK_CRATES.contains(&dependency.as_str())
                && !CLIENT_CRATES.contains(&package.as_str())
            {
                offenders.push(format!("{package} depends on {dependency}"));
            }
            // The second half of the rule: who may reach an exception. A crate that
            // takes one of them inherits a transport without naming any client, so this
            // is the one shape the denylist above cannot see.
            if CLIENT_CRATES.contains(&dependency.as_str())
                && !ALLOWED_CLIENT_DEPENDENTS.contains(&package.as_str())
            {
                offenders.push(format!(
                    "{package} depends on {dependency}, which carries an HTTP client — \
                     only {} may",
                    ALLOWED_CLIENT_DEPENDENTS.join(" and ")
                ));
            }
        }
    }

    for package in forbidden_locked_packages(root)? {
        offenders.push(format!(
            "Cargo.lock holds {package}: declare grammers-client with default-features = \
             false, so that there is one SQLite in the binary"
        ));
    }

    if offenders.is_empty() {
        println!(
            "network isolation ok: {} are the only crates that may reach the network, \
             and only {} depend on them (invariant I1).",
            CLIENT_CRATES.join(", "),
            ALLOWED_CLIENT_DEPENDENTS.join(" and ")
        );
        return Ok(());
    }

    Err(format!(
        "invariant I1 violated:\n  {}\n\n\
         All analysis is local. The exceptions are {} — stage S13's API path, the \
         transcription module's updates and the Telegram collector, each started only on an \
         explicit user action — and the front ends are the only crates that may reach them, so no export can \
         carry a request underneath itself. If a new stage genuinely needs the network, \
         that is an owner decision recorded in docs/__arch__/open-questions.md, not a \
         dependency added in passing.",
        offenders.join("\n  "),
        CLIENT_CRATES.join(", ")
    ))
}

/// Every workspace member's manifest, taken from `workspace.members`.
///
/// Read from the root manifest rather than hard-coded, because the two paths this used to
/// walk — `crates/*` and the desktop shell — are a description of today's layout. A
/// member added anywhere else was not checked at all, which is a gap the member's author
/// would have no way to notice.
///
/// Glob members (`crates/*`) are expanded by reading the directory they name.
fn workspace_manifests(root: &Path) -> Result<Vec<std::path::PathBuf>, String> {
    let root_manifest = root.join("Cargo.toml");
    let text = std::fs::read_to_string(&root_manifest)
        .map_err(|error| format!("could not read {}: {error}", root_manifest.display()))?;
    let parsed = text
        .parse::<toml::Table>()
        .map_err(|error| format!("could not parse {}: {error}", root_manifest.display()))?;

    let workspace = parsed.get("workspace").and_then(toml::Value::as_table);

    let members = workspace
        .and_then(|workspace| workspace.get("members"))
        .and_then(toml::Value::as_array)
        .ok_or_else(|| format!("{} declares no workspace members", root_manifest.display()))?;

    // `exclude` subtracts from the glob, exactly as cargo does. Without this the check
    // walks packages cargo does not build — and it did: `crates/*` swept up
    // `homedeck-ai-api`, whose whole purpose is to be outside the workspace, and the
    // check reported the product violating I1 because of a crate the product does not
    // contain. A checker whose idea of membership differs from cargo's is wrong in both
    // directions; this is the one that bit.
    let excluded: Vec<&str> = workspace
        .and_then(|workspace| workspace.get("exclude"))
        .and_then(toml::Value::as_array)
        .map(|entries| entries.iter().filter_map(toml::Value::as_str).collect())
        .unwrap_or_default();
    let is_excluded = |path: &Path| {
        excluded
            .iter()
            .any(|entry| path == root.join(entry).join("Cargo.toml"))
    };

    let mut manifests = Vec::new();
    for member in members.iter().filter_map(toml::Value::as_str) {
        match member.strip_suffix("/*") {
            Some(parent) => {
                let dir = root.join(parent);
                let entries = std::fs::read_dir(&dir)
                    .map_err(|error| format!("could not read {}: {error}", dir.display()))?;
                for entry in entries.flatten() {
                    let manifest = entry.path().join("Cargo.toml");
                    if manifest.is_file() && !is_excluded(&manifest) {
                        manifests.push(manifest);
                    }
                }
            }
            None => {
                let manifest = root.join(member).join("Cargo.toml");
                if manifest.is_file() && !is_excluded(&manifest) {
                    manifests.push(manifest);
                }
            }
        }
    }

    if manifests.is_empty() {
        return Err("no workspace member manifests were found".to_string());
    }
    manifests.sort();
    Ok(manifests)
}

/// Dependency names declared in a manifest, however they are spelled.
///
/// Parsed with a real TOML parser rather than read line by line, because the line reader
/// this replaced saw only `dep = …`. The equally ordinary and entirely valid
///
/// ```toml
/// [dependencies.reqwest]
/// version = "0.12"
/// ```
///
/// walked straight past it: the header set "we are in dependencies" and the crate's own
/// name never appeared to the left of an `=`, so `version` and `features` were collected
/// as dependency names instead. The same held for
/// `[target.'cfg(windows)'.dependencies.reqwest]`.
///
/// That is the worst way for this particular check to fail — silently, with the gate
/// green and "network isolation ok" printed, while an HTTP client sits in the graph.
///
/// Every dependency table is walked: `dependencies`, `dev-dependencies`,
/// `build-dependencies`, and the same three under every `target.*`.
fn declared_dependencies(manifest: &str) -> Vec<String> {
    let Ok(parsed) = manifest.parse::<toml::Table>() else {
        // A manifest cargo itself could not read is not this check's business to
        // diagnose; the build will fail on it long before anything is published.
        return Vec::new();
    };

    let mut names = Vec::new();
    collect_dependency_tables(&parsed, &mut names);
    if let Some(targets) = parsed.get("target").and_then(toml::Value::as_table) {
        for platform in targets.values().filter_map(toml::Value::as_table) {
            collect_dependency_tables(platform, &mut names);
        }
    }
    names
}

/// The three dependency tables of one manifest section.
fn collect_dependency_tables(table: &toml::Table, names: &mut Vec<String>) {
    for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(dependencies) = table.get(key).and_then(toml::Value::as_table) {
            names.extend(dependencies.keys().cloned());
        }
    }
}

/// The package's own name, from `[package] name`.
///
/// Read from the manifest rather than inferred from the directory it sits in: renaming a
/// directory would otherwise change which crate the check treats as [`ALLOWED`], quietly
/// and with nothing to notice it.
fn package_name(manifest: &str) -> Option<String> {
    manifest
        .parse::<toml::Table>()
        .ok()?
        .get("package")?
        .as_table()?
        .get("name")?
        .as_str()
        .map(str::to_string)
}

#[cfg(test)]
mod list_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod bypass_tests;

#[cfg(test)]
mod against_the_real_repository;
