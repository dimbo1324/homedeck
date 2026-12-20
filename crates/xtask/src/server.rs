//! HomeDeck Server's checks (`server/`, Q70): its own Cargo workspace and lock, and a uv
//! workspace of Python services. Neither is reached by the desktop's sections, which run
//! cargo at the repository root, so the gate runs them here.
//!
//! The Rust half needs only cargo. The Python half needs `uv`: on a developer machine
//! without it the half skips with a notice, and under `CI` a missing `uv` fails, for the
//! reason the frontend's checks do (`frontend.rs`): a skip there would pass by not running.
//!
//! Tests that need Docker are `#[ignore]` (Rust) and marked `integration` (Python, run only
//! with `HOMEDECK_INTEGRATION=1`): they stay out of the gate, which must run on a machine
//! without Docker, and run with `cargo xtask server --docker`.

use std::path::Path;
use std::process::Command;

/// One command in `dir`; `Err` names it.
fn run_in(dir: &Path, label: &str, program: &str, args: &[&str]) -> Result<(), String> {
    run_with(dir, label, program, args, &[])
}

fn run_with(
    dir: &Path,
    label: &str,
    program: &str,
    args: &[&str],
    env: &[(&str, &str)],
) -> Result<(), String> {
    println!("$ ({}) {program} {}", dir.display(), args.join(" "));
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(dir)
        .envs(env.iter().copied());
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err(label.to_string()),
        Err(error) => Err(format!("{label}: `{program}` could not start: {error}")),
    }
}

fn all(results: Vec<Result<(), String>>) -> Result<(), String> {
    let failed: Vec<String> = results.into_iter().filter_map(Result::err).collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join(", "))
    }
}

/// Format, clippy, tests (unless `quick`), and cargo-deny against the root `deny.toml`.
pub(crate) fn rust_checks(root: &Path, quick: bool, docker: bool) -> Result<(), String> {
    let server = root.join("server");
    let mut results = vec![
        run_in(&server, "server fmt", "cargo", &["fmt", "--all", "--check"]),
        run_in(
            &server,
            "server clippy",
            "cargo",
            &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ],
        ),
    ];
    if !quick {
        let mut args = vec!["test", "--workspace", "--no-fail-fast"];
        if docker {
            args.extend(["--", "--include-ignored"]);
        }
        results.push(run_in(&server, "server tests", "cargo", &args));
    }
    results.push(run_in(
        &server,
        "server deny",
        "cargo",
        &["deny", "--config", "../deny.toml", "check"],
    ));
    all(results)
}

fn uv_present() -> bool {
    Command::new("uv")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Ruff (lint and format), pyright and pytest over the uv workspace.
pub(crate) fn python_checks(root: &Path, quick: bool, docker: bool) -> Result<(), String> {
    if !uv_present() {
        if std::env::var_os("CI").is_some() {
            return Err(
                "uv is missing, and CI is set: the Python services would go unchecked".into(),
            );
        }
        println!(
            "  skipped: `uv` is not installed, so the server's Python services are not checked."
        );
        return Ok(());
    }
    let python = root.join("server").join("python");
    let mut results = vec![
        run_in(
            &python,
            "server python sync",
            "uv",
            &["sync", "--all-packages", "--locked"],
        ),
        run_in(&python, "server ruff", "uv", &["run", "ruff", "check"]),
        run_in(
            &python,
            "server ruff format",
            "uv",
            &["run", "ruff", "format", "--check"],
        ),
        run_in(&python, "server pyright", "uv", &["run", "pyright"]),
    ];
    if !quick {
        let env: &[(&str, &str)] = if docker {
            &[("HOMEDECK_INTEGRATION", "1")]
        } else {
            &[]
        };
        results.push(run_with(
            &python,
            "server pytest",
            "uv",
            &["run", "pytest", "-q"],
            env,
        ));
    }
    all(results)
}
