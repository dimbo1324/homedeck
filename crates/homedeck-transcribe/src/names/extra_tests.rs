use super::*;

fn now() -> UtcDateTime {
    UtcDateTime::from_unix_seconds(1_796_000_000)
}

fn stems(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

fn job_names(folders: &Folders) -> Vec<String> {
    folders
        .jobs
        .iter()
        .map(|job| job.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_name_made_only_of_dots_and_spaces_becomes_the_fallback() {
    for name in [".", "..", " . ", ". . .", "\t", "\n\n"] {
        let cleaned = sanitise(name);
        assert!(!cleaned.is_empty(), "{name:?}");
        assert!(
            !cleaned.starts_with('.') && !cleaned.ends_with('.'),
            "{name:?}"
        );
    }
    assert_eq!(sanitise(".."), "recording");
}

#[test]
fn a_path_traversal_name_cannot_survive_as_a_path() {
    for name in [
        "../../etc/passwd",
        "..\\..\\Windows",
        "a/../b",
        "/abs/olute",
        "C:\\x",
    ] {
        let cleaned = sanitise(name);
        assert!(
            !cleaned.contains('/') && !cleaned.contains('\\'),
            "{cleaned}"
        );
        assert!(!cleaned.contains(':'), "{cleaned}");
        assert_ne!(cleaned, "..");
        assert!(
            Path::new(&cleaned).components().count() == 1,
            "{name} -> {cleaned}"
        );
    }
}

#[test]
fn a_traversal_stem_stays_inside_the_destination() {
    let folders = plan_folders(
        Path::new("/out"),
        &stems(&["../../x", "..", "a/../../b"]),
        now(),
        &|_| false,
    );
    let batch = folders.batch.clone().unwrap();
    assert!(batch.starts_with("/out"));
    for job in &folders.jobs {
        assert_eq!(job.parent().unwrap(), batch);
        assert!(!job.components().any(|part| part.as_os_str() == ".."));
    }
}

#[test]
fn reserved_device_names_are_caught_in_any_case_with_any_extension() {
    for name in ["Con", "PRN.txt", "aux.tar.gz", "Lpt9", "com9.x", "NUL "] {
        assert!(sanitise(name).starts_with('_'), "{name}");
    }
    for name in ["COM10", "LPT0", "conx", "xcon", "con-1", "nulled.mp3"] {
        assert!(!sanitise(name).starts_with('_'), "{name}");
    }
}

#[test]
fn cyrillic_names_with_spaces_and_punctuation_are_kept_as_they_are() {
    for name in [
        "Встреча с клиентом",
        "Запись №3 (финал) — копия",
        "интервью, часть 1.2",
        "日本語の会議",
    ] {
        assert_eq!(sanitise(name), name);
    }
}

#[test]
fn the_length_limit_applies_after_replacement_and_never_leaves_a_trailing_dot() {
    let exact = "a".repeat(MAX_NAME_CHARS);
    assert_eq!(sanitise(&exact), exact);
    let over = "a".repeat(MAX_NAME_CHARS + 1);
    assert_eq!(sanitise(&over).chars().count(), MAX_NAME_CHARS);

    let dotted = format!("{}.tail", "b".repeat(MAX_NAME_CHARS - 1));
    let cleaned = sanitise(&dotted);
    assert_eq!(cleaned, "b".repeat(MAX_NAME_CHARS - 1));

    let separators = format!("{}/{}", "c".repeat(60), "d".repeat(60));
    let cleaned = sanitise(&separators);
    assert_eq!(cleaned.chars().count(), MAX_NAME_CHARS);
    assert!(!cleaned.contains('/'));
}

#[test]
fn a_cleaned_name_is_cleaned_already() {
    for name in [
        "a:b",
        "con",
        "  x  ",
        "..y..",
        "ж/з",
        "t\u{7}ab",
        "я".repeat(250).as_str(),
    ] {
        let once = sanitise(name);
        assert_eq!(sanitise(&once), once, "{name:?}");
    }
}

#[test]
fn names_that_clean_to_the_same_text_are_numbered_apart() {
    let folders = plan_folders(
        Path::new("/out"),
        &stems(&["a/b", "a_b", "a:b"]),
        now(),
        &|_| false,
    );
    assert_eq!(job_names(&folders), ["a_b", "a_b (2)", "a_b (3)"]);
}

#[test]
fn case_only_differences_collide_and_the_first_keeps_its_spelling() {
    let folders = plan_folders(
        Path::new("/out"),
        &stems(&["Talk", "talk", "TALK"]),
        now(),
        &|_| false,
    );
    assert_eq!(job_names(&folders), ["Talk", "talk (2)", "TALK (3)"]);
}

#[test]
fn numbering_skips_every_name_already_on_disk() {
    let taken = |path: &Path| {
        ["talk", "talk (2)", "talk (3)"]
            .iter()
            .any(|name| path == Path::new("/out").join(name))
    };
    let folders = plan_folders(Path::new("/out"), &stems(&["talk"]), now(), &taken);
    assert_eq!(job_names(&folders), ["talk (4)"]);
}

#[test]
fn the_fallback_name_is_numbered_like_any_other() {
    let folders = plan_folders(Path::new("/out"), &stems(&["..", "..."]), now(), &|_| false);
    assert_eq!(job_names(&folders), ["recording", "recording (2)"]);
}

#[test]
fn an_empty_batch_plans_nothing() {
    let folders = plan_folders(Path::new("/out"), &[], now(), &|_| false);
    assert_eq!(folders.batch, None);
    assert!(folders.jobs.is_empty());
}

#[test]
fn a_hundred_equal_names_get_a_hundred_distinct_folders() {
    let many: Vec<String> = (0..100).map(|_| "talk".to_string()).collect();
    let folders = plan_folders(Path::new("/out"), &many, now(), &|_| false);
    let mut names = job_names(&folders);
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 100);
}

#[test]
fn the_batch_folder_name_has_no_character_a_file_system_refuses() {
    let name = batch_folder_name(now());
    assert_eq!(name, "homedeck-transcripts_2026-11-30T00-53-20Z");
    assert_eq!(sanitise(&name), name);
    assert!(name.is_ascii());
}

#[test]
fn a_batch_of_one_has_no_batch_folder_and_a_batch_of_two_has() {
    assert_eq!(
        plan_folders(Path::new("/o"), &stems(&["a"]), now(), &|_| false).batch,
        None
    );
    assert!(
        plan_folders(Path::new("/o"), &stems(&["a", "b"]), now(), &|_| false)
            .batch
            .is_some()
    );
}

#[test]
fn a_destination_with_spaces_and_cyrillic_is_kept_whole() {
    let destination = Path::new("/home/Иван Петров/Рабочий стол");
    let folders = plan_folders(destination, &stems(&["встреча"]), now(), &|_| false);
    assert_eq!(folders.jobs, [destination.join("встреча")]);
}
