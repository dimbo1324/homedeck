use std::collections::HashSet;
use std::path::PathBuf;

use super::*;

fn every_error() -> Vec<TranscribeError> {
    vec![
        TranscribeError::NoInputs,
        TranscribeError::BadLanguage("RU".to_string()),
        TranscribeError::UnknownModel("x".to_string()),
        TranscribeError::ModelNoLanguage {
            model: "m".to_string(),
            language: "xx".to_string(),
        },
        TranscribeError::NoModelForLanguage("xx".to_string()),
        TranscribeError::ModelNotInstalled(PathBuf::from("/m.gguf")),
        TranscribeError::ModelIncompatible {
            model: "m".to_string(),
            reason: "old".to_string(),
        },
        TranscribeError::EngineMissing(PathBuf::from("/t")),
        TranscribeError::FfmpegMissing("ffprobe"),
        TranscribeError::CompanionMissing(PathBuf::from("/v.bin")),
        TranscribeError::NonAsciiTools(PathBuf::from("/т")),
        TranscribeError::NoDestination,
        TranscribeError::Destination {
            path: PathBuf::from("/d"),
            reason: "no".to_string(),
        },
        TranscribeError::BadParallel { got: 11, max: 10 },
        TranscribeError::HotwordsMissing(PathBuf::from("/h.txt")),
        TranscribeError::Cancelled,
        TranscribeError::Io {
            context: "cannot read".to_string(),
            source: std::io::Error::other("disk"),
        },
    ]
}

#[test]
fn every_error_has_its_own_stable_code() {
    let errors = every_error();
    let codes: HashSet<&str> = errors.iter().map(TranscribeError::code).collect();
    assert_eq!(codes.len(), errors.len());
    for code in codes {
        assert!(!code.is_empty());
        assert!(
            code.bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'_'),
            "{code}"
        );
    }
}

#[test]
fn codes_match_their_named_constants() {
    let pairs = [
        (TranscribeError::NoInputs, code::NO_INPUTS),
        (
            TranscribeError::BadLanguage(String::new()),
            code::BAD_LANGUAGE,
        ),
        (
            TranscribeError::UnknownModel(String::new()),
            code::UNKNOWN_MODEL,
        ),
        (TranscribeError::NoDestination, code::NO_DESTINATION),
        (
            TranscribeError::FfmpegMissing("ffmpeg"),
            code::FFMPEG_MISSING,
        ),
        (
            TranscribeError::BadParallel { got: 0, max: 10 },
            code::BAD_PARALLEL,
        ),
        (TranscribeError::Cancelled, code::CANCELLED),
        (
            TranscribeError::EngineMissing(PathBuf::new()),
            code::ENGINE_MISSING,
        ),
        (
            TranscribeError::NonAsciiTools(PathBuf::new()),
            code::NON_ASCII_TOOLS,
        ),
        (
            TranscribeError::HotwordsMissing(PathBuf::new()),
            code::HOTWORDS_MISSING,
        ),
        (
            TranscribeError::Io {
                context: String::new(),
                source: std::io::Error::other("x"),
            },
            code::IO,
        ),
    ];
    for (error, expected) in pairs {
        assert_eq!(error.code(), expected);
    }
}

#[test]
fn messages_name_what_the_person_must_fix() {
    let message = |error: TranscribeError| error.to_string();
    assert!(
        message(TranscribeError::BadParallel { got: 11, max: 10 }).contains("between 1 and 10")
    );
    assert!(message(TranscribeError::BadParallel { got: 11, max: 10 }).contains("11"));
    assert!(message(TranscribeError::BadLanguage("RU".to_string())).contains("\"RU\""));
    assert!(message(TranscribeError::FfmpegMissing("ffprobe")).starts_with("ffprobe"));
    assert!(message(TranscribeError::EngineMissing(PathBuf::from("/t"))).contains("/t"));
    assert!(
        message(TranscribeError::ModelIncompatible {
            model: "gigaam".to_string(),
            reason: "engine too old".to_string()
        })
        .contains("engine too old")
    );
    assert_eq!(
        message(TranscribeError::Io {
            context: "cannot read".to_string(),
            source: std::io::Error::other("disk")
        }),
        "cannot read: disk"
    );
}

#[test]
fn an_io_error_keeps_its_source() {
    let error = TranscribeError::Io {
        context: "c".to_string(),
        source: std::io::Error::other("disk"),
    };
    let source = std::error::Error::source(&error).expect("a source");
    assert_eq!(source.to_string(), "disk");
}

#[test]
fn warning_codes_are_distinct_from_error_codes() {
    let warnings = [
        warning::LOW_MEMORY,
        warning::PDF_NO_BROWSER,
        warning::PDF_FAILED,
        warning::GPU_FAILED_RETRIED_ON_CPU,
        warning::HOTWORDS_IGNORED,
        warning::KEEP_AWAKE_UNAVAILABLE,
        warning::NO_CPU_BUILD,
    ];
    let unique: HashSet<&str> = warnings.into_iter().collect();
    assert_eq!(unique.len(), warnings.len());
    let errors: HashSet<&str> = every_error().iter().map(TranscribeError::code).collect();
    assert!(unique.is_disjoint(&errors));
}

#[test]
fn the_failure_codes_a_job_carries_are_distinct_and_known() {
    let job_codes = [
        code::EXTRACT_FAILED,
        code::ENGINE_FAILED,
        code::BAD_ENGINE_OUTPUT,
        code::WRITE_FAILED,
        code::CANCELLED,
        code::NOT_MEDIA,
        code::NO_AUDIO,
        code::TOO_LONG,
    ];
    let unique: HashSet<&str> = job_codes.into_iter().collect();
    assert_eq!(unique.len(), job_codes.len());
}
