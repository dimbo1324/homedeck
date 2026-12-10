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

fn find(launcher: &FakeLauncher, inputs: &[PathBuf], recursive: bool) -> Discovery {
    discover_with(
        launcher,
        inputs,
        recursive,
        &|_| 0,
        Some(Path::new("ffprobe")),
        &CancellationToken::new(),
    )
}

fn media() -> FakeLauncher {
    FakeLauncher::default().with_default_probe(60.0, 1)
}

fn problem_of<'a>(discovery: &'a Discovery, name: &str) -> &'a Option<InputProblem> {
    &discovery
        .inputs
        .iter()
        .find(|input| input.name == name)
        .unwrap()
        .problem
}

#[test]
fn an_empty_folder_has_no_recordings_and_starts_no_probe() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = media();
    let found = find(&launcher, &[dir.path().to_path_buf()], true);
    assert!(found.inputs.is_empty());
    assert_eq!(found.searched_folders.len(), 1);
    assert!(launcher.commands_of("ffprobe").is_empty());
}

#[test]
fn a_folder_with_only_unsupported_files_has_no_recordings() {
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "notes.txt",
        "photo.jpg",
        "movie.avi",
        "noextension",
        "archive.mp3.zip",
        ".mp3",
    ] {
        touch(&dir.path().join(name));
    }
    let launcher = media();
    let found = find(&launcher, &[dir.path().to_path_buf()], true);
    assert!(found.inputs.is_empty(), "{:?}", names(&found));
    assert!(launcher.commands_of("ffprobe").is_empty());
}

#[test]
fn an_unsupported_file_given_directly_is_listed_with_its_reason_and_never_probed() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("notes.txt"));
    let launcher = media();
    let found = find(&launcher, &[dir.path().join("notes.txt")], true);
    assert_eq!(names(&found), ["notes.txt"]);
    assert_eq!(
        problem_of(&found, "notes.txt"),
        &Some(InputProblem::UnsupportedExtension)
    );
    assert!(launcher.commands_of("ffprobe").is_empty());
    assert!(found.searched_folders.is_empty());
}

#[test]
fn extensions_are_matched_in_any_case() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.MP3", "b.Mp4", "c.M4A", "d.WAV", "e.mkv"] {
        touch(&dir.path().join(name));
    }
    let found = find(&media(), &[dir.path().to_path_buf()], false);
    assert_eq!(names(&found), ["a.MP3", "b.Mp4", "c.M4A", "d.WAV", "e.mkv"]);
}

#[test]
fn subfolders_are_searched_only_when_asked_and_at_any_depth() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("top.mp3"));
    touch(&dir.path().join("one/two/three/deep.mp3"));
    let flat = find(&media(), &[dir.path().to_path_buf()], false);
    assert_eq!(names(&flat), ["top.mp3"]);
    let deep = find(&media(), &[dir.path().to_path_buf()], true);
    assert_eq!(names(&deep), ["deep.mp3", "top.mp3"]);
}

#[test]
fn equal_names_in_different_folders_are_both_listed_with_their_own_paths() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("a/talk.mp3"));
    touch(&dir.path().join("b/talk.mp3"));
    let found = find(&media(), &[dir.path().to_path_buf()], true);
    assert_eq!(names(&found), ["talk.mp3", "talk.mp3"]);
    assert_ne!(found.inputs[0].path, found.inputs[1].path);
}

#[test]
fn a_file_found_in_a_folder_and_given_directly_is_listed_once() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("a.mp3"));
    touch(&dir.path().join("b.mp3"));
    let inputs = [dir.path().join("b.mp3"), dir.path().to_path_buf()];
    let found = find(&media(), &inputs, true);
    assert_eq!(names(&found), ["b.mp3", "a.mp3"]);
}

#[test]
fn two_spellings_of_one_path_are_one_recording() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("sub/a.mp3"));
    let plain = dir.path().join("sub/a.mp3");
    let roundabout = dir.path().join("sub/../sub/./a.mp3");
    let found = find(&media(), &[plain, roundabout], true);
    assert_eq!(found.inputs.len(), 1);
}

#[test]
fn a_directory_named_like_a_recording_is_searched_not_probed() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("album.mp3/inside.wav"));
    let launcher = media();
    let found = find(&launcher, &[dir.path().to_path_buf()], true);
    assert_eq!(names(&found), ["inside.wav"]);
    let direct = find(&launcher, &[dir.path().join("album.mp3")], true);
    assert_eq!(names(&direct), ["inside.wav"]);
    assert_eq!(direct.searched_folders.len(), 1);
}

#[test]
fn a_missing_path_is_listed_as_not_found_in_the_given_order() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("a.mp3"));
    let inputs = [dir.path().join("missing.mp3"), dir.path().join("a.mp3")];
    let found = find(&media(), &inputs, true);
    assert_eq!(names(&found), ["missing.mp3", "a.mp3"]);
    assert_eq!(
        problem_of(&found, "missing.mp3"),
        &Some(InputProblem::NotFound)
    );
    assert_eq!(found.inputs[0].size_bytes, 0);
}

#[test]
fn the_size_in_bytes_is_the_files() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.mp3"), vec![0_u8; 1234]).unwrap();
    let found = find(&media(), &[dir.path().join("a.mp3")], true);
    assert_eq!(found.inputs[0].size_bytes, 1234);
}

#[test]
fn files_in_a_folder_are_sorted_by_path_with_cyrillic_after_latin() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["б.mp3", "a.mp3", "я.mp3", "B.mp3", "а.mp3"] {
        touch(&dir.path().join(name));
    }
    let found = find(&media(), &[dir.path().to_path_buf()], false);
    assert_eq!(names(&found), ["B.mp3", "a.mp3", "а.mp3", "б.mp3", "я.mp3"]);
}

#[test]
fn names_with_spaces_and_cyrillic_are_listed_whole() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("Встреча с клиентом (1).mp4"));
    let found = find(&media(), &[dir.path().to_path_buf()], true);
    assert_eq!(names(&found), ["Встреча с клиентом (1).mp4"]);
    assert!(found.inputs[0].path.ends_with("Встреча с клиентом (1).mp4"));
}

#[test]
fn a_recording_exactly_at_the_wav_limit_passes_and_a_hair_over_does_not() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("edge.mp3"));
    touch(&dir.path().join("over.mp3"));
    let launcher = FakeLauncher::default()
        .with_probe("edge.mp3", MAX_DURATION_SECS as f64, 1)
        .with_probe("over.mp3", MAX_DURATION_SECS as f64 + 0.5, 1);
    let found = find(&launcher, &[dir.path().to_path_buf()], false);
    assert_eq!(problem_of(&found, "edge.mp3"), &None);
    assert_eq!(
        problem_of(&found, "over.mp3"),
        &Some(InputProblem::TooLong {
            duration_secs: MAX_DURATION_SECS as f64 + 0.5,
            max_secs: MAX_DURATION_SECS
        })
    );
}

#[test]
fn an_unknown_duration_is_accepted_and_left_unknown() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("a.mp3"));
    let launcher = FakeLauncher::default().with_default_probe(f64::NAN, 1);
    let found = find(&launcher, &[dir.path().to_path_buf()], false);
    assert_eq!(found.inputs[0].duration_secs, None);
    assert_eq!(found.inputs[0].problem, None);
    assert_eq!(found.inputs[0].audio_tracks, Some(1));
}

#[test]
fn a_file_that_ffprobe_refuses_is_not_media() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("fake.mp3"));
    let found = find(&FakeLauncher::default(), &[dir.path().to_path_buf()], false);
    assert_eq!(
        problem_of(&found, "fake.mp3"),
        &Some(InputProblem::NotMedia)
    );
    assert_eq!(found.inputs[0].duration_secs, None);
    assert_eq!(found.inputs[0].audio_tracks, None);
}

#[test]
fn a_video_without_any_audio_has_no_audio_for_track_zero() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("silent.mp4"));
    let launcher = FakeLauncher::default().with_default_probe(30.0, 0);
    let found = find(&launcher, &[dir.path().to_path_buf()], false);
    assert_eq!(
        problem_of(&found, "silent.mp4"),
        &Some(InputProblem::NoAudio { track: 0 })
    );
    assert_eq!(found.inputs[0].audio_tracks, Some(0));
}

#[test]
fn each_recording_is_judged_against_its_own_track() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("a.mp4"));
    touch(&dir.path().join("b.mp4"));
    let launcher = FakeLauncher::default().with_default_probe(30.0, 2);
    let wanted = |path: &str| if path.ends_with("b.mp4") { 2 } else { 1 };
    let found = discover_with(
        &launcher,
        &[dir.path().to_path_buf()],
        false,
        &wanted,
        Some(Path::new("ffprobe")),
        &CancellationToken::new(),
    );
    assert_eq!(problem_of(&found, "a.mp4"), &None);
    assert_eq!(
        problem_of(&found, "b.mp4"),
        &Some(InputProblem::NoAudio { track: 2 })
    );
}

#[test]
fn many_recordings_are_all_probed_once_whatever_the_thread_count() {
    let dir = tempfile::tempdir().unwrap();
    for index in 0..25 {
        touch(&dir.path().join(format!("r{index:02}.mp3")));
    }
    let launcher = media();
    let found = find(&launcher, &[dir.path().to_path_buf()], false);
    assert_eq!(found.inputs.len(), 25);
    assert_eq!(launcher.commands_of("ffprobe").len(), 25);
    assert!(
        found
            .inputs
            .iter()
            .all(|input| input.duration_secs == Some(60.0))
    );
}

#[test]
fn nothing_given_finds_nothing() {
    let found = find(&media(), &[], true);
    assert!(found.inputs.is_empty() && found.searched_folders.is_empty());
}

#[test]
fn the_same_folder_given_twice_lists_its_files_once() {
    let dir = tempfile::tempdir().unwrap();
    touch(&dir.path().join("a.mp3"));
    let inputs = [dir.path().to_path_buf(), dir.path().to_path_buf()];
    let found = find(&media(), &inputs, true);
    assert_eq!(names(&found), ["a.mp3"]);
}
