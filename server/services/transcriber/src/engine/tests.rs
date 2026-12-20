use std::path::Path;

use serde_json::json;

use super::*;
use crate::models::tests::config;

fn choice(language: &str) -> Choice {
    Choice {
        backend: "whisper",
        file: "ggml-large-v3-q5_0.bin".into(),
        language: language.into(),
    }
}

#[test]
fn the_arguments_are_those_homedecks_engine_builds_without_diarization() {
    let config = config(Path::new("/data/models"));
    let vad = Path::new("/data/models")
        .join("ggml-silero-v6.2.0.bin")
        .to_string_lossy()
        .into_owned();
    let args = arguments(
        &config,
        &choice("es"),
        Path::new("/data/models/ggml-large-v3-q5_0.bin"),
        Path::new("/tmp/w/audio.wav"),
        Path::new("/tmp/w/result"),
    );
    assert_eq!(
        args,
        [
            "--backend",
            "whisper",
            "-m",
            "/data/models/ggml-large-v3-q5_0.bin",
            "-f",
            "/tmp/w/audio.wav",
            "-l",
            "es",
            "-t",
            "4",
            "--vad",
            "-vm",
            vad.as_str(),
            "-pp",
            "-ojf",
            "-of",
            "/tmp/w/result",
        ]
    );
}

#[test]
fn no_argument_lets_the_engine_download_or_diarize() {
    let config = config(Path::new("/m"));
    let args = arguments(
        &config,
        &choice("auto"),
        Path::new("/m/x"),
        Path::new("/w/a.wav"),
        Path::new("/w/r"),
    );
    for forbidden in [
        "--auto-download",
        "-hfr",
        "--hf-repo",
        "--cache-dir",
        "--diarize",
    ] {
        assert!(!args.iter().any(|a| a == forbidden), "{forbidden}");
    }
    assert_eq!(
        args[args.iter().position(|a| a == "-l").unwrap() + 1],
        "auto"
    );
}

#[test]
fn the_text_is_the_segments_joined_with_their_white_space_collapsed() {
    let json = json!({
        "result": {"language": "RU"},
        "transcription": [
            {"text": " Привет,  мир. ", "offsets": {"from": 0, "to": 1000}},
            {"text": "\n"},
            {"text": "Как дела?\n"},
            {"offsets": {}},
        ]
    });
    let transcript = parse(&json).unwrap();
    assert_eq!(transcript.text, "Привет, мир. Как дела?");
    assert_eq!(transcript.lang.as_deref(), Some("ru"));
}

#[test]
fn a_silent_recording_is_an_empty_text_not_an_error() {
    let transcript = parse(&json!({"transcription": []})).unwrap();
    assert_eq!(
        transcript,
        Transcript {
            text: String::new(),
            lang: None
        }
    );
}

#[test]
fn a_result_without_segments_or_of_the_wrong_shape_is_unreadable() {
    for value in [
        json!({}),
        json!({"transcription": 5}),
        json!([1]),
        json!(null),
    ] {
        assert!(parse(&value).is_none(), "{value}");
    }
}

#[test]
fn nul_characters_and_an_empty_language_are_dropped() {
    let transcript =
        parse(&json!({"result": {"language": " "}, "transcription": [{"text": "a\u{0}b"}]}))
            .unwrap();
    assert_eq!(transcript.text, "ab");
    assert!(transcript.lang.is_none());
}

#[test]
fn the_time_allowed_follows_the_recording_within_bounds() {
    assert_eq!(timeout_for(None), ENGINE_MIN_TIMEOUT);
    assert_eq!(timeout_for(Some(10.0)), ENGINE_MIN_TIMEOUT);
    assert_eq!(timeout_for(Some(3600.0)), Duration::from_secs(7500));
    assert_eq!(timeout_for(Some(1.0e9)), ENGINE_MAX_TIMEOUT);
    assert_eq!(timeout_for(Some(f64::NAN)), ENGINE_MIN_TIMEOUT);
}

#[cfg(unix)]
mod running {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn script(dir: &Path, body: &str) -> std::path::PathBuf {
        let path = dir.join("fake-crispasr");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn config_with(engine: std::path::PathBuf) -> crate::config::EngineConfig {
        let mut config = config(Path::new("/m"));
        config.crispasr = engine;
        config
    }

    // The fake reads the value after `-of`, as the real engine does, and writes `<base>.json`.
    const WRITE_RESULT: &str = r#"while [ $# -gt 0 ]; do [ "$1" = "-of" ] && base="$2"; shift; done
printf '{"result":{"language":"en"},"transcription":[{"text":" hello world "}]}' > "$base.json""#;

    #[tokio::test]
    async fn the_result_file_the_engine_writes_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let config = config_with(script(dir.path(), WRITE_RESULT));
        let transcript = transcribe(
            &config,
            &choice("en"),
            Path::new("/w/a.wav"),
            dir.path(),
            Some(5.0),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(transcript.text, "hello world");
        assert_eq!(transcript.lang.as_deref(), Some("en"));
    }

    #[tokio::test]
    async fn an_engine_that_exits_with_an_error_is_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let config = config_with(script(dir.path(), "exit 3"));
        let error = transcribe(
            &config,
            &choice("en"),
            Path::new("/w/a.wav"),
            dir.path(),
            None,
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();
        assert!(matches!(error, EngineError::Failed(reason) if reason.contains("code 3")));
    }

    #[tokio::test]
    async fn an_engine_that_writes_nothing_or_garbage_is_a_bad_result() {
        let dir = tempfile::tempdir().unwrap();
        let config = config_with(script(dir.path(), "exit 0"));
        let none = transcribe(
            &config,
            &choice("en"),
            Path::new("/w/a.wav"),
            dir.path(),
            None,
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(none, Err(EngineError::BadResult)));
        let garbage = config_with(script(
            dir.path(),
            r#"while [ $# -gt 0 ]; do [ "$1" = "-of" ] && base="$2"; shift; done; echo nope > "$base.json""#,
        ));
        let result = transcribe(
            &garbage,
            &choice("en"),
            Path::new("/w/a.wav"),
            dir.path(),
            None,
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(result, Err(EngineError::BadResult)));
    }

    #[tokio::test]
    async fn a_missing_engine_binary_is_a_failure_not_a_panic() {
        let dir = tempfile::tempdir().unwrap();
        let config = config_with(dir.path().join("nothing-here"));
        let error = transcribe(
            &config,
            &choice("en"),
            Path::new("/w/a.wav"),
            dir.path(),
            None,
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();
        assert!(matches!(error, EngineError::Failed(reason) if reason.contains("could not start")));
    }

    #[tokio::test]
    async fn cancelling_kills_the_engine_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let config = config_with(script(dir.path(), "sleep 60"));
        let cancel = CancellationToken::new();
        let stopper = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            stopper.cancel();
        });
        let started = std::time::Instant::now();
        let result = transcribe(
            &config,
            &choice("en"),
            Path::new("/w/a.wav"),
            dir.path(),
            None,
            &cancel,
        )
        .await;
        assert!(matches!(result, Err(EngineError::Cancelled)));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
