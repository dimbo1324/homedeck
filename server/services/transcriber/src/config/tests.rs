use std::path::Path;

use super::*;

#[test]
fn the_defaults_are_the_containers_layout() {
    let config = EngineConfig::from_env(Path::new("/data/models")).unwrap();
    assert_eq!(config.models_dir, Path::new("/data/models"));
    assert_eq!(config.threads, default_threads(machine::current()));
    assert_eq!(
        config.russian_model,
        "gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf"
    );
    assert_eq!(config.general_model, "ggml-large-v3-turbo-q5_0.bin");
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

fn machine(cpus: usize) -> Machine {
    Machine {
        cpus,
        memory_mb: None,
        gpu: None,
        local_model: false,
    }
}

#[test]
fn the_engine_takes_the_machines_threads_but_leaves_two_for_the_rest() {
    assert_eq!(default_threads(&machine(12)), 10);
    assert_eq!(default_threads(&machine(4)), 2);
    assert_eq!(default_threads(&machine(2)), 1);
    assert_eq!(default_threads(&machine(1)), 1);
}

#[test]
fn the_default_general_model_is_the_one_both_machine_profiles_name() {
    for profile in ["cpu.env", "nvidia.env"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../deploy/machines")
            .join(profile);
        let text = std::fs::read_to_string(&path).unwrap();
        let named = text
            .lines()
            .find_map(|line| line.strip_prefix("TRANSCRIBER_MODEL_GENERAL="))
            .unwrap();
        assert_eq!(named.trim(), DEFAULT_GENERAL_MODEL, "{profile}");
    }
}

#[test]
fn the_engine_may_run_longer_than_a_tool_but_not_for_ever() {
    assert!(ENGINE_MIN_TIMEOUT >= TOOL_TIMEOUT);
    assert!(ENGINE_MAX_TIMEOUT > ENGINE_MIN_TIMEOUT);
    assert!(PROBE_TIMEOUT < TOOL_TIMEOUT);
}
