use pretty_assertions::assert_eq;

use super::{FileState, ModelsFact, gather, judge};
use crate::doctor::finding::Status;
use crate::layout::{Layout, Mode, Vars, data_paths};

fn layout(data: &std::path::Path, vars: &[(&str, &str)]) -> Layout {
    Layout {
        mode: Mode::Host,
        deploy_dir: None,
        dotenv: None,
        vars: vars
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect::<Vars>(),
        data_dir: Some(data.to_path_buf()),
        secrets_dir: None,
        paths: Some(data_paths(data)),
    }
}

#[test]
fn files_are_present_empty_or_missing() {
    let dir = tempfile::tempdir().expect("a directory");
    let models = dir.path().join("models");
    std::fs::create_dir_all(&models).expect("a folder");
    std::fs::write(models.join("ggml-large-v3-turbo-q5_0.bin"), b"data").expect("a file");
    std::fs::write(models.join("ggml-silero-v6.2.0.bin"), b"").expect("a file");
    let ModelsFact::Folder { files, .. } = gather(&layout(dir.path(), &[]), true) else {
        panic!("a folder");
    };
    assert_eq!(
        files,
        [
            (
                "ggml-large-v3-turbo-q5_0.bin".to_string(),
                FileState::Present
            ),
            (
                "gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf".to_string(),
                FileState::Missing
            ),
            ("ggml-silero-v6.2.0.bin".to_string(), FileState::Empty),
        ]
    );
}

#[test]
fn the_names_follow_the_transcribers_variables() {
    let dir = tempfile::tempdir().expect("a directory");
    std::fs::create_dir_all(dir.path().join("models")).expect("a folder");
    let vars = [
        ("TRANSCRIBER_MODEL_GENERAL", "my-general.bin"),
        ("TRANSCRIBER_MODEL_RU", "my-ru.gguf"),
        ("TRANSCRIBER_VAD_MODEL", "my-vad.bin"),
    ];
    let ModelsFact::Folder { files, .. } = gather(&layout(dir.path(), &vars), true) else {
        panic!("a folder");
    };
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["my-general.bin", "my-ru.gguf", "my-vad.bin"]);
}

#[test]
fn everything_present_is_one_ok_line() {
    let fact = ModelsFact::Folder {
        dir: "/m".to_string(),
        files: vec![
            ("a".to_string(), FileState::Present),
            ("b".to_string(), FileState::Present),
        ],
    };
    let findings = judge(&fact, false);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].status, Status::Ok);
    assert_eq!(findings[0].detail, "2 files in /m");
}

#[test]
fn a_missing_or_empty_file_is_a_problem_with_a_fix() {
    let fact = ModelsFact::Folder {
        dir: "/m".to_string(),
        files: vec![
            ("a".to_string(), FileState::Missing),
            ("b".to_string(), FileState::Empty),
            ("c".to_string(), FileState::Present),
        ],
    };
    let findings = judge(&fact, false);
    assert_eq!(findings.len(), 2);
    assert!(
        findings
            .iter()
            .all(|finding| finding.status == Status::Problem && finding.fix.is_some())
    );
    assert_eq!(findings[0].detail, "is not in /m");
}

#[test]
fn without_the_media_profile_no_file_is_needed_and_without_a_folder_it_is_not_checked() {
    let dir = tempfile::tempdir().expect("a directory");
    assert_eq!(
        gather(&layout(dir.path(), &[]), false),
        ModelsFact::NotNeeded
    );
    assert_eq!(judge(&ModelsFact::NotNeeded, false)[0].status, Status::Ok);
    let absent = gather(&layout(dir.path(), &[]), true);
    assert!(matches!(absent, ModelsFact::NotChecked(_)));
    assert_eq!(judge(&absent, false)[0].status, Status::NotChecked);
    let mut unknown = layout(dir.path(), &[]);
    unknown.paths = None;
    assert!(matches!(gather(&unknown, true), ModelsFact::NotChecked(_)));
}

#[test]
fn the_search_model_is_always_reported_as_not_checked_when_ai_is_on() {
    let findings = judge(&ModelsFact::NotNeeded, true);
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[1].check, "models.embedding");
    assert_eq!(findings[1].status, Status::NotChecked);
}
