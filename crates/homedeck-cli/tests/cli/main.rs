//! End-to-end tests that run the real binary.
//!
//! Unit tests cover the pieces; these cover the thing a user actually invokes —
//! argument parsing, exit codes, which stream output lands on, and the JSON contract —
//! none of which can be verified by calling a function, because they are properties of
//! the process.
//!
//! Every test points `HOME`/`APPDATA` at a temporary directory. Without that the suite
//! would read and write the developer's real settings, profiles and export history, and
//! `history` would report their actual projects.

mod assistant;
mod baseline;
mod basics;
mod export;
mod git_scan;
mod handoff_ask;
mod history_doctor;
mod knowledge;
mod mcp;
mod packs;
mod sanitize;
mod settings;
mod telegram;
mod transcribe;
mod verify_allow;

use std::path::Path;
use std::process::{Command, Output};

/// Path of the binary under test. Cargo builds it before running this target and hands
/// us the path, so this never runs a stale copy or a different installation.
fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_homedeck")
}

struct Sandbox {
    home: tempfile::TempDir,
    project: tempfile::TempDir,
    out: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let project = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(project.path().join("src")).unwrap();
        std::fs::write(project.path().join("src/main.py"), "print('hello')\n").unwrap();
        std::fs::write(project.path().join("README.md"), "# Demo\n").unwrap();
        std::fs::write(project.path().join("requirements.txt"), "requests\n").unwrap();
        Self {
            home: tempfile::tempdir().unwrap(),
            project,
            out: tempfile::tempdir().unwrap(),
        }
    }

    /// Adds a file containing a credential-shaped value. Synthetic and obviously fake.
    fn with_secret(self) -> Self {
        std::fs::write(
            self.project.path().join(".env"),
            concat!("API_KEY=", "totally-fake-value-0001\n"),
        )
        .unwrap();
        self
    }

    fn project_config(self, contents: &str) -> Self {
        std::fs::write(self.project.path().join(".homedeck.toml"), contents).unwrap();
        self
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// Runs the binary with something on stdin. `key set` reads its key from there and
    /// from nowhere else, so testing it at all requires this.
    fn run_with_stdin(&self, args: &[&str], input: &str) -> Output {
        use std::io::Write;

        let mut child = self
            .command(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(binary());
        command
            .args(args)
            .env("HOME", self.home.path())
            .env("APPDATA", self.home.path())
            .env("LOCALAPPDATA", self.home.path())
            .env("USERPROFILE", self.home.path())
            .env("XDG_CONFIG_HOME", self.home.path());
        command
    }

    /// Switches the API path on, through the same two commands a user would use.
    ///
    /// Deliberately not by writing the settings file at a computed path: that path is
    /// platform-specific, and a test that hard-codes it stops testing the product the
    /// day the layout changes. `settings export` then `settings import` is the supported
    /// round trip, so this also keeps that pair honest.
    fn enable_api_path(&self) -> &Self {
        let file = self.home.path().join("settings-under-test.json");
        let path = file.display().to_string();
        let exported = self.run(&["settings", "export", &path]);
        assert_eq!(exported.status.code(), Some(0), "{}", stderr(&exported));

        let raw = std::fs::read_to_string(&file).unwrap();
        let mut settings: serde_json::Value = serde_json::from_str(&raw).unwrap();
        settings["ai_api_enabled"] = serde_json::Value::Bool(true);
        std::fs::write(&file, serde_json::to_string_pretty(&settings).unwrap()).unwrap();

        let imported = self.run(&["settings", "import", &path]);
        assert_eq!(imported.status.code(), Some(0), "{}", stderr(&imported));
        self
    }

    fn project(&self) -> &Path {
        self.project.path()
    }

    fn out(&self) -> &Path {
        self.out.path()
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn json(output: &Output) -> serde_json::Value {
    serde_json::from_str(&stdout(output)).unwrap_or_else(|error| {
        panic!(
            "stdout was not valid JSON ({error}).\nstdout:\n{}\nstderr:\n{}",
            stdout(output),
            stderr(output)
        )
    })
}

fn code(output: &Output) -> i32 {
    output
        .status
        .code()
        .expect("process was killed by a signal")
}

/// Every path under `root`, recursively. A non-recursive listing would not notice a
/// file written into a subdirectory, which is exactly what "writes nothing anywhere"
/// has to rule out.
fn listing(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, found: &mut Vec<String>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap())
            .collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().unwrap().is_dir() {
                walk(&entry.path(), &format!("{name}/"), found);
            }
            found.push(name);
        }
    }
    let mut found = Vec::new();
    walk(root, "", &mut found);
    found
}

/// Every `.db` under the sandboxed home, so a test need not know where `AppPaths`
/// decided to put it on this platform.
fn find_databases(root: &Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(find_databases(&path));
        } else if path.extension().is_some_and(|ext| ext == "db") {
            found.push(path);
        }
    }
    found
}

/// Builds a git repository in `root` through `git2` — never by shelling out to `git`,
/// which `.ai/project/12-domain-rules.md` forbids tests from depending on.
fn init_repository_with_commit(root: &Path) -> git2::Repository {
    let repository = git2::Repository::init(root).unwrap();
    let mut index = repository.index().unwrap();
    index
        .add_all(["README.md"], git2::IndexAddOption::DEFAULT, None)
        .unwrap();
    index.write().unwrap();
    let tree_id = index.write_tree().unwrap();
    let signature = git2::Signature::now("Test", "test@example.local").unwrap();
    {
        let tree = repository.find_tree(tree_id).unwrap();
        repository
            .commit(Some("HEAD"), &signature, &signature, "seed", &tree, &[])
            .unwrap();
    }
    repository
}

fn stage(repository: &git2::Repository, relative: &str) {
    let mut index = repository.index().unwrap();
    index
        .add_all([relative], git2::IndexAddOption::DEFAULT, None)
        .unwrap();
    index.write().unwrap();
}

/// Commits `relative` with `contents`, then commits its removal. The credential is gone
/// from the working tree and still in the history — the exact situation `--history`
/// exists for.
fn commit_then_delete(repository: &git2::Repository, relative: &str, contents: &str) {
    let root = repository.workdir().unwrap().to_path_buf();
    std::fs::write(root.join(relative), contents).unwrap();
    stage(repository, relative);
    commit_index(repository, "add the file");

    std::fs::remove_file(root.join(relative)).unwrap();
    let mut index = repository.index().unwrap();
    index.remove_path(Path::new(relative)).unwrap();
    index.write().unwrap();
    commit_index(repository, "remove the file");
}

fn commit_index(repository: &git2::Repository, message: &str) {
    let mut index = repository.index().unwrap();
    let tree_id = index.write_tree().unwrap();
    let tree = repository.find_tree(tree_id).unwrap();
    let signature = git2::Signature::now("Test", "test@example.local").unwrap();
    let parents = match repository
        .head()
        .ok()
        .and_then(|head| head.peel_to_commit().ok())
    {
        Some(parent) => vec![parent],
        None => Vec::new(),
    };
    let refs: Vec<&git2::Commit<'_>> = parents.iter().collect();
    repository
        .commit(Some("HEAD"), &signature, &signature, message, &tree, &refs)
        .unwrap();
    drop(tree);
}

/// A bundle shaped like an export, with just the parts the API path reads.
///
/// A real `homedeck export` would do, and takes seconds; what `ask` actually consumes is
/// `AI_CONTEXT/` plus optionally `06_security_scan.json`, so building those directly
/// keeps each test about one thing.
fn bundle_with_context(sandbox: &Sandbox, name: &str, scan_json: Option<&str>) -> String {
    let bundle = sandbox.out().join(name);
    std::fs::create_dir_all(bundle.join("AI_CONTEXT")).unwrap();
    std::fs::write(
        bundle.join("AI_CONTEXT").join("00_overview.md"),
        "# Overview\n\nA demo project.\n",
    )
    .unwrap();
    if let Some(json) = scan_json {
        std::fs::write(bundle.join("06_security_scan.json"), json).unwrap();
    }
    bundle.display().to_string()
}

/// Runs `homedeck mcp` as a process, writes `lines` to its stdin, closes it, and parses
/// every response line.
///
/// A process, not the loop called in-process: the framing, the flushing and the promise
/// that nothing but protocol reaches stdout are properties of the program, and an
/// in-process test cannot observe any of them.
fn mcp_session(sandbox: &Sandbox, lines: &[String]) -> (Vec<serde_json::Value>, String, i32) {
    use std::io::Write;

    let mut child = Command::new(binary())
        .arg("mcp")
        .env("HOME", sandbox.home.path())
        .env("APPDATA", sandbox.home.path())
        .env("LOCALAPPDATA", sandbox.home.path())
        .env("USERPROFILE", sandbox.home.path())
        .env("XDG_CONFIG_HOME", sandbox.home.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();

    {
        let stdin = child.stdin.as_mut().unwrap();
        for line in lines {
            writeln!(stdin, "{line}").unwrap();
        }
    }
    // Dropping stdin is how a client shuts the server down; the process must then exit
    // on its own rather than having to be killed.
    drop(child.stdin.take());

    let output = child.wait_with_output().unwrap();
    let stdout_text = String::from_utf8_lossy(&output.stdout).into_owned();
    let responses = stdout_text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line).unwrap_or_else(|error| {
                panic!("stdout carried something that is not JSON-RPC ({error}): {line}")
            })
        })
        .collect();

    (
        responses,
        String::from_utf8_lossy(&output.stderr).into_owned(),
        output.status.code().unwrap_or(-1),
    )
}

fn rpc(id: u32, method: &str, params: serde_json::Value) -> String {
    serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}
