use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use homedeck_core::{CancellationToken, display_path};
use walkdir::WalkDir;

use crate::media::{Probe, probe};
use crate::model::{DiscoveredInput, Discovery, InputProblem, MAX_DURATION_SECS, MEDIA_EXTENSIONS};
use crate::process::{Launcher, SystemLauncher};

const PROBE_THREADS: usize = 4;

/// Turns what a person gave — files and folders — into the recordings a run would
/// transcribe, each checked with ffprobe, and the paths it would not, with the reason.
///
/// A folder is searched for [`MEDIA_EXTENSIONS`] files, its subfolders too when
/// `recursive`; links inside it are skipped and a link given directly is refused, so the
/// search never leaves the tree it was pointed at.
pub fn discover(
    inputs: &[PathBuf],
    recursive: bool,
    track: u32,
    ffprobe: Option<&Path>,
    cancel: &CancellationToken,
) -> Discovery {
    discover_with(
        &SystemLauncher,
        inputs,
        recursive,
        &|_| track,
        ffprobe,
        cancel,
    )
}

struct Entry {
    path: String,
    name: String,
    size_bytes: u64,
    probe: Option<PathBuf>,
    duration_secs: Option<f64>,
    audio_tracks: Option<u32>,
    problem: Option<InputProblem>,
    unprobed: bool,
}

impl Entry {
    fn rejected(path: &Path, problem: InputProblem) -> Self {
        Self {
            path: display_path(path),
            name: file_name(path),
            size_bytes: 0,
            probe: None,
            duration_secs: None,
            audio_tracks: None,
            problem: Some(problem),
            unprobed: false,
        }
    }
}

pub(crate) fn discover_with(
    launcher: &dyn Launcher,
    inputs: &[PathBuf],
    recursive: bool,
    track_for: &(dyn Fn(&str) -> u32 + Sync),
    ffprobe: Option<&Path>,
    cancel: &CancellationToken,
) -> Discovery {
    let mut entries: Vec<Entry> = Vec::new();
    let mut searched_folders = Vec::new();
    let mut seen = HashSet::new();

    for input in inputs {
        if cancel.is_cancelled() {
            break;
        }
        let absolute = std::path::absolute(input).unwrap_or_else(|_| input.clone());
        let metadata = match std::fs::symlink_metadata(&absolute) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                push(
                    &mut entries,
                    &mut seen,
                    Entry::rejected(&absolute, InputProblem::NotFound),
                );
                continue;
            }
            Err(error) => {
                let problem = InputProblem::Unreadable {
                    reason: error.to_string(),
                };
                push(&mut entries, &mut seen, Entry::rejected(&absolute, problem));
                continue;
            }
        };
        if metadata.file_type().is_symlink() {
            push(
                &mut entries,
                &mut seen,
                Entry::rejected(&absolute, InputProblem::Link),
            );
        } else if metadata.is_dir() {
            searched_folders.push(display_path(&canonical(&absolute)));
            for file in walk_folder(&absolute, recursive, cancel, &mut entries, &mut seen) {
                push(&mut entries, &mut seen, candidate(&file));
            }
        } else if has_media_extension(&absolute) {
            push(&mut entries, &mut seen, candidate(&absolute));
        } else {
            push(
                &mut entries,
                &mut seen,
                Entry::rejected(&absolute, InputProblem::UnsupportedExtension),
            );
        }
    }

    probe_all(launcher, &mut entries, track_for, ffprobe, cancel);

    Discovery {
        inputs: entries
            .into_iter()
            .filter(|entry| !entry.unprobed)
            .map(|entry| DiscoveredInput {
                path: entry.path,
                name: entry.name,
                size_bytes: entry.size_bytes,
                duration_secs: entry.duration_secs,
                audio_tracks: entry.audio_tracks,
                problem: entry.problem,
            })
            .collect(),
        searched_folders,
    }
}

fn push(entries: &mut Vec<Entry>, seen: &mut HashSet<String>, entry: Entry) {
    if seen.insert(entry.path.clone()) {
        entries.push(entry);
    }
}

fn candidate(path: &Path) -> Entry {
    let real = canonical(path);
    Entry {
        path: display_path(&real),
        name: file_name(path),
        size_bytes: std::fs::metadata(&real).map_or(0, |metadata| metadata.len()),
        probe: Some(real),
        duration_secs: None,
        audio_tracks: None,
        problem: None,
        unprobed: false,
    }
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn has_media_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            let extension = extension.to_ascii_lowercase();
            MEDIA_EXTENSIONS.contains(&extension.as_str())
        })
}

fn walk_folder(
    folder: &Path,
    recursive: bool,
    cancel: &CancellationToken,
    entries: &mut Vec<Entry>,
    seen: &mut HashSet<String>,
) -> Vec<PathBuf> {
    let mut walker = WalkDir::new(folder).follow_links(false).min_depth(1);
    if !recursive {
        walker = walker.max_depth(1);
    }
    let mut files = Vec::new();
    for entry in walker {
        if cancel.is_cancelled() {
            break;
        }
        match entry {
            Ok(entry) => {
                if entry.file_type().is_file() && has_media_extension(entry.path()) {
                    files.push(entry.into_path());
                }
            }
            Err(error) => {
                if let Some(path) = error.path() {
                    let problem = InputProblem::Unreadable {
                        reason: error.to_string(),
                    };
                    push(entries, seen, Entry::rejected(path, problem));
                }
            }
        }
    }
    files.sort();
    files
}

fn probe_all(
    launcher: &dyn Launcher,
    entries: &mut [Entry],
    track_for: &(dyn Fn(&str) -> u32 + Sync),
    ffprobe: Option<&Path>,
    cancel: &CancellationToken,
) {
    let pending: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.probe.is_some())
        .map(|(index, _)| index)
        .collect();
    let Some(ffprobe) = ffprobe else {
        for index in pending {
            entries[index].problem = Some(InputProblem::Unreadable {
                reason: "ffprobe was not found".to_string(),
            });
        }
        return;
    };

    let sources: Vec<PathBuf> = pending
        .iter()
        .filter_map(|&index| entries[index].probe.clone())
        .collect();
    let results: Mutex<Vec<Option<Probe>>> = Mutex::new(sources.iter().map(|_| None).collect());
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..PROBE_THREADS.min(sources.len()) {
            scope.spawn(|| {
                loop {
                    let slot = next.fetch_add(1, Ordering::SeqCst);
                    if slot >= sources.len() || cancel.is_cancelled() {
                        return;
                    }
                    let outcome = probe(launcher, ffprobe, &sources[slot], cancel);
                    if let Ok(mut results) = results.lock() {
                        results[slot] = Some(outcome);
                    }
                }
            });
        }
    });
    let results = results
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    for (index, result) in pending.iter().zip(results) {
        let entry = &mut entries[*index];
        let Some(result) = result else {
            entry.unprobed = true;
            continue;
        };
        let track = track_for(&entry.path);
        match result {
            Probe::NotMedia => entry.problem = Some(InputProblem::NotMedia),
            Probe::Unreadable(reason) => entry.problem = Some(InputProblem::Unreadable { reason }),
            Probe::Media {
                duration_secs,
                audio_tracks,
            } => {
                entry.duration_secs = duration_secs;
                entry.audio_tracks = Some(audio_tracks);
                if audio_tracks <= track {
                    entry.problem = Some(InputProblem::NoAudio { track });
                } else if let Some(duration) = duration_secs
                    && duration > MAX_DURATION_SECS as f64
                {
                    entry.problem = Some(InputProblem::TooLong {
                        duration_secs: duration,
                        max_secs: MAX_DURATION_SECS,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeLauncher;

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }

    fn names(discovery: &Discovery) -> Vec<&str> {
        discovery
            .inputs
            .iter()
            .map(|input| input.name.as_str())
            .collect()
    }

    fn run(launcher: &FakeLauncher, inputs: &[PathBuf], recursive: bool) -> Discovery {
        discover_with(
            launcher,
            inputs,
            recursive,
            &|_| 0,
            Some(Path::new("ffprobe")),
            &CancellationToken::new(),
        )
    }

    fn everything_is_media() -> FakeLauncher {
        FakeLauncher::default().with_default_probe(60.0, 1)
    }

    #[test]
    fn a_folder_is_searched_recursively_or_not_and_sorted_by_path() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("b.mp3"));
        touch(&dir.path().join("a.MP4"));
        touch(&dir.path().join("notes.txt"));
        touch(&dir.path().join("sub/c.wav"));
        let launcher = everything_is_media();
        let inputs = [dir.path().to_path_buf()];

        let deep = run(&launcher, &inputs, true);
        assert_eq!(names(&deep), ["a.MP4", "b.mp3", "c.wav"]);
        assert_eq!(deep.searched_folders.len(), 1);
        assert!(deep.inputs.iter().all(|input| input.problem.is_none()));

        let flat = run(&launcher, &inputs, false);
        assert_eq!(names(&flat), ["a.MP4", "b.mp3"]);
    }

    #[test]
    fn the_given_order_is_kept_and_duplicates_dropped() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("a.mp3"));
        touch(&dir.path().join("b.mp3"));
        let inputs = [
            dir.path().join("b.mp3"),
            dir.path().join("a.mp3"),
            dir.path().join("b.mp3"),
            dir.path().to_path_buf(),
        ];
        let found = run(&everything_is_media(), &inputs, true);
        assert_eq!(names(&found), ["b.mp3", "a.mp3"]);
    }

    #[test]
    fn problems_are_named() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("good.mp3"));
        touch(&dir.path().join("broken.mp3"));
        touch(&dir.path().join("silent.mp4"));
        touch(&dir.path().join("huge.mkv"));
        touch(&dir.path().join("doc.pdf"));
        let launcher = FakeLauncher::default()
            .with_probe("good.mp3", 10.0, 1)
            .with_probe("silent.mp4", 10.0, 0)
            .with_probe("huge.mkv", MAX_DURATION_SECS as f64 + 1.0, 1);
        let inputs = [
            dir.path().join("good.mp3"),
            dir.path().join("broken.mp3"),
            dir.path().join("silent.mp4"),
            dir.path().join("huge.mkv"),
            dir.path().join("doc.pdf"),
            dir.path().join("missing.mp3"),
        ];
        let found = run(&launcher, &inputs, true);
        let problems: Vec<_> = found
            .inputs
            .iter()
            .map(|input| input.problem.clone())
            .collect();
        assert_eq!(problems[0], None);
        assert_eq!(problems[1], Some(InputProblem::NotMedia));
        assert_eq!(problems[2], Some(InputProblem::NoAudio { track: 0 }));
        assert!(matches!(problems[3], Some(InputProblem::TooLong { .. })));
        assert_eq!(problems[4], Some(InputProblem::UnsupportedExtension));
        assert_eq!(problems[5], Some(InputProblem::NotFound));
        assert_eq!(found.inputs[0].duration_secs, Some(10.0));
        assert_eq!(found.inputs[0].audio_tracks, Some(1));
        assert_eq!(found.inputs[0].size_bytes, 1);
    }

    #[test]
    fn a_track_beyond_the_streams_has_no_audio() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("two.mp4"));
        let launcher = FakeLauncher::default().with_probe("two.mp4", 5.0, 2);
        let inputs = [dir.path().join("two.mp4")];
        let found = discover_with(
            &launcher,
            &inputs,
            true,
            &|_| 2,
            Some(Path::new("ffprobe")),
            &CancellationToken::new(),
        );
        assert_eq!(
            found.inputs[0].problem,
            Some(InputProblem::NoAudio { track: 2 })
        );
    }

    #[test]
    fn without_ffprobe_every_recording_is_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("a.mp3"));
        let found = discover_with(
            &everything_is_media(),
            &[dir.path().join("a.mp3")],
            true,
            &|_| 0,
            None,
            &CancellationToken::new(),
        );
        assert!(matches!(
            found.inputs[0].problem,
            Some(InputProblem::Unreadable { .. })
        ));
    }

    #[test]
    fn paths_carry_no_verbatim_prefix() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("a.mp3"));
        let found = run(&everything_is_media(), &[dir.path().join("a.mp3")], true);
        assert!(!found.inputs[0].path.starts_with(r"\\?\"));
        assert!(Path::new(&found.inputs[0].path).is_absolute());
    }

    #[test]
    fn a_cancelled_search_returns_what_it_had() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("a.mp3"));
        let cancel = CancellationToken::new();
        cancel.cancel();
        let found = discover_with(
            &everything_is_media(),
            &[dir.path().to_path_buf()],
            true,
            &|_| 0,
            Some(Path::new("ffprobe")),
            &cancel,
        );
        assert!(found.inputs.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_skipped_inside_folders_and_refused_when_given() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        touch(&outside.path().join("secret.mp3"));
        touch(&dir.path().join("real.mp3"));
        std::os::unix::fs::symlink(
            outside.path().join("secret.mp3"),
            dir.path().join("link.mp3"),
        )
        .unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("linked-dir")).unwrap();

        let launcher = everything_is_media();
        let inside = run(&launcher, &[dir.path().to_path_buf()], true);
        assert_eq!(names(&inside), ["real.mp3"]);

        let direct = run(&launcher, &[dir.path().join("link.mp3")], true);
        assert_eq!(direct.inputs[0].problem, Some(InputProblem::Link));
        let direct_dir = run(&launcher, &[dir.path().join("linked-dir")], true);
        assert_eq!(direct_dir.inputs[0].problem, Some(InputProblem::Link));
    }
}

#[cfg(test)]
mod extra_tests;
