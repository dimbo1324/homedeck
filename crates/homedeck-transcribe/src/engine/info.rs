use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime};

use homedeck_core::CancellationToken;
use regex::Regex;

use crate::process::{CommandSpec, Launcher, SystemLauncher};
use crate::{Result, TranscribeError};

const PROBE_TIMEOUT: Duration = Duration::from_secs(20);

// Both patterns are constants that the tests below exercise, so compiling them cannot fail.
static VERSION_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^\s*version\s*:\s*(\S+)").expect("a fixed, valid pattern"));
static VERSION_BANNER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)crispasr\s+v?(\d+(?:\.\d+)+)").expect("a fixed, valid pattern")
});

type CacheKey = (PathBuf, Option<SystemTime>, Vec<String>);

static CACHE: LazyLock<Mutex<HashMap<CacheKey, EngineInfo>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// What an engine says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EngineInfo {
    pub version: Option<String>,
    /// The names from `--list-backends-json`; empty when the engine did not answer.
    pub backends: Vec<String>,
}

/// Runs `--version` and `--list-backends-json`, each with a 20 s limit. `args` are the
/// build's own extra arguments and come first. An engine that starts but answers
/// nothing readable gives an empty [`EngineInfo`]; one that cannot be started or hangs is
/// an error.
pub fn engine_info(executable: &Path, args: &[String]) -> Result<EngineInfo> {
    engine_info_with(&SystemLauncher, executable, args)
}

pub(crate) fn engine_info_with(
    launcher: &dyn Launcher,
    executable: &Path,
    args: &[String],
) -> Result<EngineInfo> {
    let version_text = ask(launcher, executable, args, "--version")?;
    let backends_text = ask(launcher, executable, args, "--list-backends-json")?;
    Ok(EngineInfo {
        version: parse_version(&version_text),
        backends: parse_backends(&backends_text),
    })
}

/// [`engine_info_with`] remembered per executable, modification time and arguments for
/// the life of the process; an answer that tells nothing is not remembered.
pub(crate) fn cached_engine_info(
    launcher: &dyn Launcher,
    executable: &Path,
    args: &[String],
) -> Result<EngineInfo> {
    let modified = std::fs::metadata(executable)
        .and_then(|metadata| metadata.modified())
        .ok();
    let key = (executable.to_path_buf(), modified, args.to_vec());
    if let Some(info) = lock_cache().get(&key) {
        return Ok(info.clone());
    }
    let info = engine_info_with(launcher, executable, args)?;
    if info.version.is_some() || !info.backends.is_empty() {
        lock_cache().insert(key, info.clone());
    }
    Ok(info)
}

fn lock_cache() -> std::sync::MutexGuard<'static, HashMap<CacheKey, EngineInfo>> {
    CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn ask(launcher: &dyn Launcher, executable: &Path, args: &[String], flag: &str) -> Result<String> {
    let mut all = args.to_vec();
    all.push(flag.to_string());
    let spec = CommandSpec::new(executable, all).with_timeout(PROBE_TIMEOUT);
    let mut text = String::new();
    let outcome = launcher
        .run(&spec, &CancellationToken::new(), &mut |_| {}, &mut |line| {
            text.push_str(line);
            text.push('\n');
        })
        .map_err(|source| TranscribeError::Io {
            context: format!("cannot run {}", executable.display()),
            source,
        })?;
    if outcome.timed_out {
        return Err(TranscribeError::Io {
            context: format!("{} {flag} did not answer", executable.display()),
            source: std::io::ErrorKind::TimedOut.into(),
        });
    }
    if outcome.code != Some(0) {
        return Ok(String::new());
    }
    Ok(text)
}

pub(crate) fn parse_version(text: &str) -> Option<String> {
    VERSION_BLOCK
        .captures(text)
        .or_else(|| VERSION_BANNER.captures(text))
        .map(|captures| captures[1].to_string())
}

pub(crate) fn parse_backends(text: &str) -> Vec<String> {
    let start = text.find('{');
    let end = text.rfind('}');
    let (Some(start), Some(end)) = (start, end) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text[start..=end]) else {
        return Vec::new();
    };
    value
        .get("backends")
        .and_then(|backends| backends.as_array())
        .map(|backends| {
            backends
                .iter()
                .filter_map(|backend| backend.get("name")?.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Dotted numbers compared part by part; a missing part counts as zero and anything after
/// the digits of a part (`58-rc1`) is ignored.
pub(crate) fn version_at_least(version: &str, minimum: &str) -> bool {
    let parts = |text: &str| -> Vec<u64> {
        text.trim_start_matches('v')
            .split('.')
            .map(|part| {
                part.chars()
                    .take_while(char::is_ascii_digit)
                    .collect::<String>()
                    .parse()
                    .unwrap_or(0)
            })
            .collect()
    };
    let (have, need) = (parts(version), parts(minimum));
    for index in 0..have.len().max(need.len()) {
        let left = have.get(index).copied().unwrap_or(0);
        let right = need.get(index).copied().unwrap_or(0);
        if left != right {
            return left > right;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION_OUTPUT: &str = "crispasr 0.8.58 (git ce620b0c, Release)\n\
        version       : 0.8.58\n\
        commit        : ce620b0c\n";

    #[test]
    fn the_version_comes_from_the_block_then_the_banner() {
        assert_eq!(parse_version(VERSION_OUTPUT).as_deref(), Some("0.8.58"));
        assert_eq!(
            parse_version("crispasr 0.9.1 (git abc, Release)").as_deref(),
            Some("0.9.1")
        );
        assert_eq!(parse_version("nothing here"), None);
    }

    #[test]
    fn backends_are_read_from_the_json_even_with_a_banner_before_it() {
        let text = "crispasr 0.8.58\n{\"backends\":[{\"name\":\"gigaam\",\"caps\":[\"a\"]},{\"name\":\"whisper\"}]}\n";
        assert_eq!(parse_backends(text), ["gigaam", "whisper"]);
        assert!(parse_backends("{ not json").is_empty());
        assert!(parse_backends("").is_empty());
        assert!(parse_backends("{\"other\":1}").is_empty());
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(version_at_least("0.8.58", "0.8.58"));
        assert!(version_at_least("0.10.0", "0.9.9"));
        assert!(version_at_least("1.0", "0.8.58"));
        assert!(!version_at_least("0.8.57", "0.8.58"));
        assert!(version_at_least("0.8.58-rc1", "0.8.58"));
        assert!(version_at_least("v0.8.59", "0.8.58.0"));
    }
}
