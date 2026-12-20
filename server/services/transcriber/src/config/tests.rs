use std::path::Path;

use super::*;

#[test]
fn the_defaults_are_the_containers_layout() {
    let config = EngineConfig::from_env(Path::new("/data/models")).unwrap();
    assert_eq!(config.models_dir, Path::new("/data/models"));
    assert_eq!(config.threads, 4);
    assert_eq!(
        config.russian_model,
        "gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf"
    );
    assert_eq!(config.general_model, "ggml-large-v3-q5_0.bin");
    assert_eq!(config.vad_model, "ggml-silero-v6.2.0.bin");
    assert_eq!(config.crispasr.file_name().unwrap(), "crispasr");
    assert!(
        config
            .ffprobe
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("ffprobe")
    );
}

#[test]
fn the_engine_may_run_longer_than_a_tool_but_not_for_ever() {
    assert!(ENGINE_MIN_TIMEOUT >= TOOL_TIMEOUT);
    assert!(ENGINE_MAX_TIMEOUT > ENGINE_MIN_TIMEOUT);
    assert!(PROBE_TIMEOUT < TOOL_TIMEOUT);
}
