use std::collections::HashSet;
use std::path::{Path, PathBuf};

use homedeck_core::time::UtcDateTime;

const MAX_NAME_CHARS: usize = 100;
/// Linux and macOS allow 255 bytes per name, and the longest file written beside the
/// folder's own name is `<name>.transcribe.log`: a name in Chinese or emoji fits the
/// character limit long before it fits that.
const MAX_NAME_BYTES: usize = 200;
const FALLBACK_NAME: &str = "recording";
const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A folder name that is valid on Windows, macOS and Linux alike.
pub(crate) fn sanitise(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|character| match character {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            control if control.is_control() => '_',
            other => other,
        })
        .collect();
    let mut bytes = 0;
    let truncated: String = replaced
        .chars()
        .take(MAX_NAME_CHARS)
        .take_while(|character| {
            bytes += character.len_utf8();
            bytes <= MAX_NAME_BYTES
        })
        .collect();
    let trimmed = truncated.trim_matches([' ', '.']).to_string();
    if trimmed.is_empty() {
        return FALLBACK_NAME.to_string();
    }
    let base = trimmed.split('.').next().unwrap_or_default().trim_end();
    if RESERVED
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(base))
    {
        return format!("_{trimmed}");
    }
    trimmed
}

pub(crate) fn batch_folder_name(now: UtcDateTime) -> String {
    format!(
        "homedeck-transcripts_{:04}-{:02}-{:02}T{:02}-{:02}-{:02}Z",
        now.year, now.month, now.day, now.hour, now.minute, now.second
    )
}

pub(crate) struct Folders {
    pub(crate) batch: Option<PathBuf>,
    pub(crate) jobs: Vec<PathBuf>,
}

/// Where each recording's results go: `<destination>/<stem>/` for one, a timestamped
/// batch folder holding one folder per recording for several. A name already taken —
/// on disk or by another job, in any letter case — gets ` (2)`, ` (3)`.
pub(crate) fn plan_folders(
    destination: &Path,
    stems: &[String],
    now: UtcDateTime,
    exists: &dyn Fn(&Path) -> bool,
) -> Folders {
    let batch = (stems.len() > 1).then(|| {
        let name = batch_folder_name(now);
        let taken = |candidate: &str| exists(&destination.join(candidate));
        destination.join(unique(&name, &taken))
    });
    let parent = batch.clone().unwrap_or_else(|| destination.to_path_buf());
    let mut used: HashSet<String> = HashSet::new();
    let jobs = stems
        .iter()
        .map(|stem| {
            let base = sanitise(stem);
            let taken = |candidate: &str| {
                used.contains(&candidate.to_lowercase()) || exists(&parent.join(candidate))
            };
            let name = unique(&base, &taken);
            used.insert(name.to_lowercase());
            parent.join(name)
        })
        .collect();
    Folders { batch, jobs }
}

fn unique(base: &str, taken: &dyn Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|number| format!("{base} ({number})"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| base.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> UtcDateTime {
        UtcDateTime::from_unix_seconds(1_796_000_000)
    }

    fn stems(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn forbidden_and_control_characters_are_replaced() {
        assert_eq!(sanitise("a<b>c:d\"e/f\\g|h?i*j"), "a_b_c_d_e_f_g_h_i_j");
        assert_eq!(sanitise("tab\there\nnew"), "tab_here_new");
    }

    #[test]
    fn trailing_dots_and_spaces_go_and_empty_names_get_a_fallback() {
        assert_eq!(sanitise("talk. . "), "talk");
        assert_eq!(sanitise("..."), "recording");
        assert_eq!(sanitise("   "), "recording");
        assert_eq!(sanitise(""), "recording");
    }

    #[test]
    fn windows_reserved_names_are_prefixed() {
        assert_eq!(sanitise("CON"), "_CON");
        assert_eq!(sanitise("nul"), "_nul");
        assert_eq!(sanitise("com1.final"), "_com1.final");
        assert_eq!(sanitise("console"), "console");
    }

    #[test]
    fn long_names_are_cut_on_a_character_boundary() {
        let name = "я".repeat(300);
        assert_eq!(sanitise(&name).chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn long_names_also_stay_within_the_byte_limit_of_unix_file_systems() {
        for name in ["я".repeat(150), "語".repeat(90), "🎙".repeat(70)] {
            let cut = sanitise(&name);
            assert!(cut.len() <= MAX_NAME_BYTES, "{} bytes", cut.len());
            assert!(format!("{cut}.transcribe.log").len() <= 255);
            assert!(name.starts_with(&cut));
        }
        assert_eq!(sanitise(&"я".repeat(150)).chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn one_recording_goes_straight_under_the_destination() {
        let folders = plan_folders(Path::new("/out"), &stems(&["talk"]), now(), &|_| false);
        assert_eq!(folders.batch, None);
        assert_eq!(folders.jobs, [PathBuf::from("/out/talk")]);
    }

    #[test]
    fn several_recordings_share_a_utc_batch_folder() {
        let folders = plan_folders(Path::new("/out"), &stems(&["a", "b"]), now(), &|_| false);
        let batch = folders.batch.unwrap();
        assert_eq!(
            batch.file_name().unwrap().to_string_lossy(),
            "homedeck-transcripts_2026-11-30T00-53-20Z"
        );
        assert_eq!(folders.jobs, [batch.join("a"), batch.join("b")]);
    }

    #[test]
    fn collisions_with_disk_and_between_jobs_get_numbers() {
        let existing = |path: &Path| path == Path::new("/out/talk");
        let folders = plan_folders(Path::new("/out"), &stems(&["talk"]), now(), &existing);
        assert_eq!(folders.jobs, [PathBuf::from("/out/talk (2)")]);

        let folders = plan_folders(Path::new("/x"), &stems(&["A", "a", "a"]), now(), &|_| false);
        let names: Vec<_> = folders
            .jobs
            .iter()
            .map(|job| job.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["A", "a (2)", "a (3)"]);
    }

    #[test]
    fn a_taken_batch_folder_is_numbered() {
        let taken = batch_folder_name(now());
        let existing = |path: &Path| path.file_name().is_some_and(|name| *name == *taken);
        let folders = plan_folders(Path::new("/out"), &stems(&["a", "b"]), now(), &existing);
        let batch = folders.batch.unwrap();
        assert!(batch.to_string_lossy().ends_with("Z (2)"));
    }

    #[test]
    fn sanitising_applies_to_job_folders() {
        let folders = plan_folders(Path::new("/out"), &stems(&["a:b"]), now(), &|_| false);
        assert_eq!(folders.jobs, [PathBuf::from("/out/a_b")]);
    }
}

#[cfg(test)]
mod extra_tests;
