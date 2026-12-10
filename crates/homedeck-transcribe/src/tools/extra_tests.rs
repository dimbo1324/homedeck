use super::*;
use crate::process::Outcome;
use crate::testing::ScriptedLauncher;

fn ok() -> Outcome {
    Outcome {
        code: Some(0),
        ..Outcome::default()
    }
}

#[test]
fn the_version_is_the_first_line_trimmed() {
    let launcher = ScriptedLauncher::new(
        &[
            "  ffmpeg version 7.1 Copyright (c) 2000-2024  ",
            "built with gcc",
        ],
        ok(),
    );
    assert_eq!(
        tool_version(&launcher, Path::new("ffmpeg")).as_deref(),
        Some("ffmpeg version 7.1 Copyright (c) 2000-2024")
    );
    assert_eq!(
        launcher.commands.lock().unwrap()[0],
        "ffmpeg -version".to_string()
    );
}

#[test]
fn a_tool_that_fails_or_says_nothing_has_no_version() {
    let failing = ScriptedLauncher::new(
        &["usage"],
        Outcome {
            code: Some(1),
            ..Outcome::default()
        },
    );
    assert_eq!(tool_version(&failing, Path::new("ffmpeg")), None);
    let silent = ScriptedLauncher::new(&[], ok());
    assert_eq!(tool_version(&silent, Path::new("ffmpeg")), None);
    let timed_out = ScriptedLauncher::new(
        &["x"],
        Outcome {
            code: None,
            cancelled: false,
            timed_out: true,
        },
    );
    assert_eq!(tool_version(&timed_out, Path::new("ffmpeg")), None);
    assert_eq!(
        tool_version(&ScriptedLauncher::failing_to_start(), Path::new("nope")),
        None
    );
}

#[test]
fn a_blank_browser_override_is_ignored() {
    let env = |name: &str| (name == BROWSER_ENV).then(|| "   ".to_string());
    let found = find_browser(&env, &|_| true, &|name| Some(PathBuf::from(name)));
    let found = found.expect("a default browser is found");
    assert_ne!(found.to_string_lossy().trim(), "");
    assert_eq!(find_browser(&env, &|_| false, &|_| None), None);
}

#[test]
fn a_blank_new_variable_falls_through_to_the_old_one() {
    let env = |name: &str| match name {
        BROWSER_ENV => Some(String::new()),
        LEGACY_BROWSER_ENV => Some("/opt/old".to_string()),
        _ => None,
    };
    assert_eq!(
        find_browser(&env, &|_| true, &|_| None),
        Some(PathBuf::from("/opt/old"))
    );
}

#[test]
fn no_browser_anywhere_is_none() {
    assert_eq!(find_browser(&|_| None, &|_| false, &|_| None), None);
}

#[test]
fn a_bundled_ffmpeg_is_found_when_nothing_is_on_the_path() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("ffmpeg").join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join(executable_file("ffprobe")), b"").unwrap();
    let layout = ToolsLayout::new(dir.path());
    let found = find_media_tool(&layout, "ffprobe").expect("found");
    if find_on_path("ffprobe").is_none() {
        assert_eq!(found, bin.join(executable_file("ffprobe")));
    }
}

#[test]
fn a_folder_without_the_bundle_finds_nothing_beyond_the_path() {
    let dir = tempfile::tempdir().unwrap();
    let layout = ToolsLayout::new(dir.path());
    let found = find_media_tool(&layout, "definitely-not-a-real-tool-name");
    assert_eq!(found, None);
}

#[test]
fn a_directory_named_like_the_tool_is_not_a_tool() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(
        dir.path()
            .join("ffmpeg")
            .join("bin")
            .join(executable_file("only-a-folder")),
    )
    .unwrap();
    let layout = ToolsLayout::new(dir.path());
    assert_eq!(find_media_tool(&layout, "only-a-folder"), None);
}

#[test]
fn executables_get_the_platform_suffix() {
    assert_eq!(executable_file("ffmpeg").ends_with(".exe"), cfg!(windows));
}

#[test]
fn host_memory_never_reports_more_available_than_total() {
    let (total, available) = host_memory();
    if let (Some(total), Some(available)) = (total, available) {
        assert!(total >= available);
        assert!(total > 0);
    }
}
