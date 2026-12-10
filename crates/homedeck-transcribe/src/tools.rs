use std::path::{Path, PathBuf};
use std::time::Duration;

use homedeck_core::CancellationToken;

use crate::layout::ToolsLayout;
use crate::process::{CommandSpec, Launcher};

pub(crate) const BROWSER_ENV: &str = "HOMEDECK_TRANSCRIBE_BROWSER";
pub(crate) const LEGACY_BROWSER_ENV: &str = "TRANSCRIBE_BROWSER";
const VERSION_TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(executable_file(name)))
        .find(|candidate| candidate.is_file())
}

fn executable_file(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// ffmpeg or ffprobe: on `PATH`, else in `<tools>/ffmpeg/bin`.
pub(crate) fn find_media_tool(layout: &ToolsLayout, name: &str) -> Option<PathBuf> {
    find_on_path(name).or_else(|| {
        let bundled = layout
            .root()
            .join("ffmpeg")
            .join("bin")
            .join(executable_file(name));
        bundled.is_file().then_some(bundled)
    })
}

/// The first line of `<tool> -version`.
pub(crate) fn tool_version(launcher: &dyn Launcher, tool: &Path) -> Option<String> {
    let spec = CommandSpec::new(tool, vec!["-version".to_string()]).with_timeout(VERSION_TIMEOUT);
    let mut first = None;
    let outcome = launcher
        .run(&spec, &CancellationToken::new(), &mut |_| {}, &mut |line| {
            if first.is_none() {
                first = Some(line.trim().to_string());
            }
        })
        .ok()?;
    if outcome.succeeded() { first } else { None }
}

/// The Chromium-based browser that prints PDFs. A browser named by
/// `HOMEDECK_TRANSCRIBE_BROWSER` (then the standalone tool's `TRANSCRIBE_BROWSER`) is the
/// only one tried when set.
pub(crate) fn find_browser(
    env: &dyn Fn(&str) -> Option<String>,
    exists: &dyn Fn(&Path) -> bool,
    on_path: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<PathBuf> {
    let override_path = [BROWSER_ENV, LEGACY_BROWSER_ENV]
        .iter()
        .find_map(|name| env(name).filter(|value| !value.trim().is_empty()));
    if let Some(value) = override_path {
        let path = PathBuf::from(value);
        return exists(&path).then_some(path);
    }
    if cfg!(windows) {
        let program_files_x86 =
            env("ProgramFiles(x86)").unwrap_or_else(|| "C:/Program Files (x86)".to_string());
        let program_files = env("ProgramFiles").unwrap_or_else(|| "C:/Program Files".to_string());
        let candidates = [
            PathBuf::from(&program_files_x86).join("Microsoft/Edge/Application/msedge.exe"),
            PathBuf::from(&program_files).join("Microsoft/Edge/Application/msedge.exe"),
            PathBuf::from(&program_files).join("Google/Chrome/Application/chrome.exe"),
        ];
        return candidates.into_iter().find(|path| exists(path));
    }
    if cfg!(target_os = "macos") {
        return [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| exists(path));
    }
    [
        "google-chrome",
        "chromium",
        "chromium-browser",
        "microsoft-edge",
    ]
    .into_iter()
    .find_map(on_path)
}

pub(crate) fn find_browser_on_this_machine() -> Option<PathBuf> {
    find_browser(
        &|name| std::env::var(name).ok(),
        &|path| path.is_file(),
        &find_on_path,
    )
}

/// Total and available physical memory. Read through the machine snapshot, the only call
/// `homedeck-system` offers for it, so it costs a process and socket listing: ask once
/// per run, not per tick.
pub(crate) fn host_memory() -> (Option<u64>, Option<u64>) {
    match homedeck_system::snapshot() {
        Ok(snapshot) => (snapshot.total_memory_bytes, snapshot.available_memory_bytes),
        Err(_) => (None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    #[test]
    fn the_override_is_the_only_candidate_and_the_new_name_wins() {
        let env = env_of(&[(BROWSER_ENV, "/opt/new"), (LEGACY_BROWSER_ENV, "/opt/old")]);
        let found = find_browser(&env, &|_| true, &|_| None);
        assert_eq!(found, Some(PathBuf::from("/opt/new")));

        let legacy = env_of(&[(LEGACY_BROWSER_ENV, "/opt/old")]);
        assert_eq!(
            find_browser(&legacy, &|_| true, &|_| None),
            Some(PathBuf::from("/opt/old"))
        );
    }

    #[test]
    fn an_override_that_does_not_exist_is_not_replaced_by_another_browser() {
        let env = env_of(&[(BROWSER_ENV, "/opt/missing")]);
        let anything = |_: &str| Some(PathBuf::from("/usr/bin/chromium"));
        assert_eq!(find_browser(&env, &|_| false, &anything), None);
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn linux_looks_on_the_path_in_order() {
        let env = env_of(&[]);
        let on_path = |name: &str| (name == "chromium").then(|| PathBuf::from("/usr/bin/chromium"));
        assert_eq!(
            find_browser(&env, &|_| false, &on_path),
            Some(PathBuf::from("/usr/bin/chromium"))
        );
        assert_eq!(find_browser(&env, &|_| false, &|_| None), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_tries_edge_before_chrome() {
        let env = env_of(&[("ProgramFiles", "C:/PF"), ("ProgramFiles(x86)", "C:/PF86")]);
        let chrome_only = |path: &Path| path.to_string_lossy().contains("chrome.exe");
        let found = find_browser(&env, &chrome_only, &|_| None).unwrap();
        assert!(found.to_string_lossy().ends_with("chrome.exe"));
        let both = |_: &Path| true;
        let found = find_browser(&env, &both, &|_| None).unwrap();
        assert!(found.to_string_lossy().contains("PF86"));
        assert!(found.to_string_lossy().ends_with("msedge.exe"));
    }
}
