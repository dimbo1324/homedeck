//! Where things live inside the tools folder, and how that folder is chosen.

use std::path::{Path, PathBuf};

use crate::model::{InstallState, ToolsDirSource};
use crate::{Result, TranscribeError};

pub const TOOLS_ENV: &str = "HOMEDECK_TRANSCRIBE_TOOLS";
pub const LEGACY_TOOLS_ENV: &str = "TRANSCRIBE_TOOLS";
pub const INSTALL_STATE_FILE: &str = "homedeck-installed.json";
/// How old a run folder of another process must be before a new run removes it: older
/// than any recording a run can take (a WAV holds about 37 hours).
pub const STALE_WORK_AGE: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 3600);

/// The tools folder: `models/`, `engines/`, `catalog/`, `downloads/`, `work/` and the
/// install state. A folder the standalone tool set up by hand has `crispasr-vulkan/` and
/// `crispasr-cpu/` instead of `engines/`, and is recognised as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolsLayout {
    root: PathBuf,
}

impl ToolsLayout {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn models_dir(&self) -> PathBuf {
        self.root.join("models")
    }

    pub fn model_file(&self, file: &str) -> PathBuf {
        self.models_dir().join(file)
    }

    /// Replaced model files kept for a rollback.
    pub fn previous_models_dir(&self) -> PathBuf {
        self.models_dir().join("previous")
    }

    pub fn engines_dir(&self) -> PathBuf {
        self.root.join("engines")
    }

    pub fn catalog_dir(&self) -> PathBuf {
        self.root.join("catalog")
    }

    pub fn remote_catalog_file(&self) -> PathBuf {
        self.catalog_dir().join("remote.json")
    }

    pub fn local_catalog_file(&self) -> PathBuf {
        self.catalog_dir().join("local.json")
    }

    pub fn downloads_dir(&self) -> PathBuf {
        self.root.join("downloads")
    }

    /// Temporary files of one run; the engine reads and writes only here, so the path
    /// must be plain ASCII.
    pub fn work_dir(&self) -> PathBuf {
        self.root.join("work")
    }

    /// Removes run folders under `work/` that another process left behind — one killed
    /// mid-run never reaches its own clean-up — once they are older than `age`. A folder
    /// of this process, or one too recent to rule out a run still working, is kept.
    /// Best effort: a folder that cannot be removed now is tried again next time.
    pub fn sweep_stale_work(&self, age: std::time::Duration) {
        let Ok(entries) = std::fs::read_dir(self.work_dir()) else {
            return;
        };
        let own = format!("-{}-", std::process::id());
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.contains(&own) {
                continue;
            }
            let old_enough = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|elapsed| elapsed >= age);
            if old_enough && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }

    pub fn install_state_file(&self) -> PathBuf {
        self.root.join(INSTALL_STATE_FILE)
    }

    /// The engine cannot open a path with non-ASCII characters.
    pub fn is_ascii(&self) -> bool {
        self.root.to_string_lossy().is_ascii()
    }

    /// The recorded install state; an absent file is an empty state, a damaged one is an
    /// error rather than a silent reset that would forget what can be rolled back.
    pub fn read_install_state(&self) -> Result<InstallState> {
        let path = self.install_state_file();
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(InstallState::default());
            }
            Err(source) => return Err(io_error(&path, "cannot read", source)),
        };
        serde_json::from_str(&text).map_err(|error| TranscribeError::Io {
            context: format!("cannot parse {}", path.display()),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, error),
        })
    }

    /// Written to a temporary file beside it and renamed over it, so a crash leaves the
    /// old state or the new one, never half of one.
    pub fn write_install_state(&self, state: &InstallState) -> Result<()> {
        let path = self.install_state_file();
        let text = serde_json::to_string_pretty(state).map_err(|error| TranscribeError::Io {
            context: "cannot serialise the install state".to_string(),
            source: std::io::Error::other(error),
        })?;
        write_atomically(&path, text.as_bytes())
    }
}

/// Picks the tools folder: the module's setting, then `HOMEDECK_TRANSCRIBE_TOOLS`, then the
/// standalone tool's `TRANSCRIBE_TOOLS`, then `~/tools/transcribe`.
pub fn resolve_tools_dir(
    setting: Option<&Path>,
    env: impl Fn(&str) -> Option<String>,
    home: Option<&Path>,
) -> Option<(PathBuf, ToolsDirSource)> {
    if let Some(path) = setting.filter(|path| !path.as_os_str().is_empty()) {
        return Some((path.to_path_buf(), ToolsDirSource::Setting));
    }
    let from_env = |name: &str| env(name).filter(|value| !value.trim().is_empty());
    if let Some(value) = from_env(TOOLS_ENV) {
        return Some((PathBuf::from(value), ToolsDirSource::HomedeckEnv));
    }
    if let Some(value) = from_env(LEGACY_TOOLS_ENV) {
        return Some((PathBuf::from(value), ToolsDirSource::LegacyEnv));
    }
    home.map(|home| {
        (
            home.join("tools").join("transcribe"),
            ToolsDirSource::Default,
        )
    })
}

/// [`resolve_tools_dir`] over the process environment and the home directory.
pub fn resolve_tools_dir_from_env(setting: Option<&Path>) -> Option<(PathBuf, ToolsDirSource)> {
    let home = homedeck_core::AppPaths::resolve()
        .ok()
        .map(|paths| paths.home_dir().to_path_buf());
    absolute_root(resolve_tools_dir(
        setting,
        |name| std::env::var(name).ok(),
        home.as_deref(),
    ))
}

/// A relative tools folder (a typed `--tools`, a variable) is taken against the current
/// directory once, here, so every consumer — the updater writing `engines/` above all —
/// works on the same absolute folder and shows the person where it is.
fn absolute_root(resolved: Option<(PathBuf, ToolsDirSource)>) -> Option<(PathBuf, ToolsDirSource)> {
    resolved.map(|(root, source)| (std::path::absolute(&root).unwrap_or(root), source))
}

pub(crate) fn io_error(path: &Path, what: &str, source: std::io::Error) -> TranscribeError {
    TranscribeError::Io {
        context: format!("{what} {}", path.display()),
        source,
    }
}

/// Writes `bytes` to `path` through a sibling temporary file and a rename.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or_else(|| {
        io_error(
            path,
            "no parent folder for",
            std::io::ErrorKind::NotFound.into(),
        )
    })?;
    std::fs::create_dir_all(parent).map_err(|source| io_error(parent, "cannot create", source))?;
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    // Two threads of one process writing the same file must not share a temporary name.
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let serial = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temporary = parent.join(format!(".{name}.{}.{serial}.tmp", std::process::id()));
    std::fs::write(&temporary, bytes)
        .map_err(|source| io_error(&temporary, "cannot write", source))?;
    std::fs::rename(&temporary, path).map_err(|source| {
        let _ = std::fs::remove_file(&temporary);
        io_error(path, "cannot replace", source)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EngineBuild, InstalledFile};

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn the_setting_wins_then_each_variable_then_home() {
        let home = Path::new("/home/someone");
        let setting = Path::new("/opt/tools");
        assert_eq!(
            resolve_tools_dir(Some(setting), no_env, Some(home)),
            Some((setting.to_path_buf(), ToolsDirSource::Setting))
        );

        let both = |name: &str| match name {
            TOOLS_ENV => Some("/a".to_string()),
            LEGACY_TOOLS_ENV => Some("/b".to_string()),
            _ => None,
        };
        assert_eq!(
            resolve_tools_dir(None, both, Some(home)),
            Some((PathBuf::from("/a"), ToolsDirSource::HomedeckEnv))
        );

        let legacy = |name: &str| (name == LEGACY_TOOLS_ENV).then(|| "/b".to_string());
        assert_eq!(
            resolve_tools_dir(None, legacy, Some(home)),
            Some((PathBuf::from("/b"), ToolsDirSource::LegacyEnv))
        );

        assert_eq!(
            resolve_tools_dir(None, no_env, Some(home)),
            Some((
                home.join("tools").join("transcribe"),
                ToolsDirSource::Default
            ))
        );
        assert_eq!(resolve_tools_dir(None, no_env, None), None);
    }

    #[test]
    fn an_empty_setting_or_variable_is_not_a_choice() {
        let home = Path::new("/home/someone");
        let blank = |_: &str| Some("  ".to_string());
        assert_eq!(
            resolve_tools_dir(Some(Path::new("")), blank, Some(home)),
            Some((
                home.join("tools").join("transcribe"),
                ToolsDirSource::Default
            ))
        );
    }

    #[test]
    fn non_ascii_roots_are_reported() {
        assert!(ToolsLayout::new("C:/tools/transcribe").is_ascii());
        assert!(!ToolsLayout::new("C:/Пользователи/tools").is_ascii());
    }

    #[test]
    fn install_state_round_trips_and_a_missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        assert_eq!(
            layout.read_install_state().unwrap(),
            InstallState::default()
        );

        let mut state = InstallState::default();
        state.current.insert(EngineBuild::Gpu, "0.8.58".to_string());
        state.files.insert(
            "model.gguf".to_string(),
            InstalledFile {
                sha256: "ab".repeat(32),
                size_bytes: 10,
                revision: None,
                installed_utc: "2026-12-10T00:00:00Z".to_string(),
                previous: None,
                previous_sha256: None,
            },
        );
        layout.write_install_state(&state).unwrap();
        assert_eq!(layout.read_install_state().unwrap(), state);
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn a_damaged_state_file_is_an_error_not_a_reset() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        std::fs::write(layout.install_state_file(), "{ not json").unwrap();
        assert!(layout.read_install_state().is_err());
    }

    #[test]
    fn a_sweep_removes_other_processes_run_folders_and_keeps_this_ones() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ToolsLayout::new(dir.path());
        let work = layout.work_dir();
        let stranger = work.join("20261210T000000Z-4000000001-0");
        let own = work.join(format!("20261210T000000Z-{}-0", std::process::id()));
        std::fs::create_dir_all(stranger.join("deep")).unwrap();
        std::fs::write(stranger.join("deep/audio.wav"), b"wav").unwrap();
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(work.join("note.txt"), b"not a run folder").unwrap();

        layout.sweep_stale_work(std::time::Duration::from_secs(3600));
        assert!(
            stranger.exists(),
            "a recent folder may belong to a run still working"
        );

        layout.sweep_stale_work(std::time::Duration::ZERO);
        assert!(!stranger.exists());
        assert!(own.exists());
        assert!(work.join("note.txt").exists());
    }

    #[test]
    fn a_sweep_without_a_work_folder_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        ToolsLayout::new(dir.path().join("absent")).sweep_stale_work(std::time::Duration::ZERO);
        assert!(!dir.path().join("absent").exists());
    }

    #[test]
    fn concurrent_atomic_writes_of_one_file_all_succeed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        std::thread::scope(|scope| {
            for writer in 0..8 {
                let path = &path;
                scope.spawn(move || {
                    for round in 0..25 {
                        write_atomically(path, format!("{writer}-{round}").as_bytes()).unwrap();
                    }
                });
            }
        });
        assert!(std::fs::read_to_string(&path).unwrap().contains('-'));
        let leftovers = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(leftovers, 1, "no temporary file is left behind");
    }

    #[test]
    fn a_relative_tools_folder_is_made_absolute_once_resolved() {
        let (root, source) =
            absolute_root(Some((PathBuf::from("tools"), ToolsDirSource::Setting))).unwrap();
        assert!(root.is_absolute(), "{}", root.display());
        assert!(root.ends_with("tools"));
        assert_eq!(source, ToolsDirSource::Setting);
        assert_eq!(absolute_root(None), None);
    }
}
