use std::path::Path;

use super::*;

pub(crate) fn config(models: &Path) -> EngineConfig {
    EngineConfig {
        crispasr: "/opt/crispasr/crispasr".into(),
        ffmpeg: "/usr/bin/ffmpeg".into(),
        ffprobe: "/usr/bin/ffprobe".into(),
        models_dir: models.to_path_buf(),
        russian_model: "gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf".into(),
        general_model: "ggml-large-v3-q5_0.bin".into(),
        vad_model: "ggml-silero-v6.2.0.bin".into(),
        threads: 4,
        temp_dir: std::env::temp_dir(),
    }
}

#[test]
fn russian_goes_to_gigaam_with_the_language_named() {
    let choice = choose(Some("ru"), &config(Path::new("/m")));
    assert_eq!(choice.backend, "gigaam-mlv2");
    assert_eq!(choice.file, "gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf");
    assert_eq!(choice.language, "ru");
}

#[test]
fn spanish_english_and_other_languages_go_to_whisper_with_their_code() {
    for code in ["es", "en", "de", "pt"] {
        let choice = choose(Some(code), &config(Path::new("/m")));
        assert_eq!(
            (choice.backend, choice.file.as_str()),
            ("whisper", "ggml-large-v3-q5_0.bin"),
            "{code}"
        );
        assert_eq!(choice.language, code);
    }
}

#[test]
fn a_missing_or_meaningless_hint_means_whisper_decides() {
    for hint in [
        None,
        Some(""),
        Some("other"),
        Some("xx-yy-zz"),
        Some("1"),
        Some("r"),
    ] {
        let choice = choose(hint, &config(Path::new("/m")));
        assert_eq!(
            (choice.backend, choice.language.as_str()),
            ("whisper", "auto"),
            "{hint:?}"
        );
    }
}

#[test]
fn a_hint_is_read_case_insensitively_and_by_its_primary_subtag() {
    for hint in ["RU", " ru ", "ru-RU", "ru_RU"] {
        assert_eq!(
            choose(Some(hint), &config(Path::new("/m"))).language,
            "ru",
            "{hint:?}"
        );
    }
    assert_eq!(
        choose(Some("es-UY"), &config(Path::new("/m"))).language,
        "es"
    );
}

#[test]
fn the_stored_model_name_is_the_file_without_its_extension() {
    let choice = choose(Some("ru"), &config(Path::new("/m")));
    assert_eq!(choice.model_name(), "gigaam-multilingual-v2-e2e-rnnt-q8_0");
    assert_eq!(
        choose(None, &config(Path::new("/m"))).model_name(),
        "ggml-large-v3-q5_0"
    );
}

#[test]
fn the_model_path_is_under_the_models_folder() {
    let choice = choose(Some("en"), &config(Path::new("/data/models")));
    assert_eq!(
        choice.path(&config(Path::new("/data/models"))),
        Path::new("/data/models/ggml-large-v3-q5_0.bin")
    );
}

#[test]
fn the_catalogs_file_names_are_the_defaults() {
    let config = config(Path::new("/m"));
    assert_eq!(
        config.russian_model,
        "gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf"
    );
    assert_eq!(config.vad_model, "ggml-silero-v6.2.0.bin");
}
