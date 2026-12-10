use std::path::Path;

use crate::engine::ResolvedEngine;
use crate::model::{DEFAULT_MAX_SPEAKERS, SpeakerMode};
use crate::process::CommandSpec;

/// Everything one CrispASR call needs. Every path is explicit and local: the engine is
/// never given a way to look a model up or download it.
pub(crate) struct EngineRequest<'a> {
    pub(crate) engine: &'a ResolvedEngine,
    pub(crate) backend: &'a str,
    pub(crate) model: &'a Path,
    pub(crate) wav: &'a Path,
    pub(crate) out_base: &'a Path,
    pub(crate) language: &'a str,
    pub(crate) threads: u32,
    pub(crate) vad: &'a Path,
    pub(crate) speakers: SpeakerMode,
    pub(crate) embedder: Option<&'a Path>,
    /// Set only for a model that takes hotwords.
    pub(crate) hotwords: Option<&'a Path>,
}

impl EngineRequest<'_> {
    pub(crate) fn arguments(&self) -> Vec<String> {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let mut args = vec![
            "--backend".to_string(),
            self.backend.to_string(),
            "-m".to_string(),
            text(self.model),
            "-f".to_string(),
            text(self.wav),
            "-l".to_string(),
            self.language.to_string(),
            "-t".to_string(),
            self.threads.to_string(),
            "--vad".to_string(),
            "-vm".to_string(),
            text(self.vad),
            "-pp".to_string(),
            "-ojf".to_string(),
            "-of".to_string(),
            text(self.out_base),
        ];

        if let (Some(embedder), Some((max, exact))) = (self.embedder, self.diarization()) {
            args.extend([
                "--diarize".to_string(),
                "--diarize-method".to_string(),
                "foxnose".to_string(),
                "--diarize-embedder".to_string(),
                text(embedder),
                "--diarize-max-speakers".to_string(),
                max.to_string(),
            ]);
            if let Some(count) = exact {
                args.extend(["--diarize-num-speakers".to_string(), count.to_string()]);
            }
        }

        if let Some(hotwords) = self.hotwords {
            args.extend(["--hotwords-file".to_string(), text(hotwords)]);
        }

        if crate::catalog::allowed_engine_args(&self.engine.args) {
            args.extend(self.engine.args.iter().cloned());
        }
        args
    }

    pub(crate) fn spec(&self) -> CommandSpec {
        CommandSpec::new(&self.engine.executable, self.arguments())
    }

    fn diarization(&self) -> Option<(u32, Option<u32>)> {
        match self.speakers {
            SpeakerMode::Off => None,
            SpeakerMode::Auto { max } => Some((max.max(1), None)),
            SpeakerMode::Exact { count } => {
                let count = count.max(1);
                Some((count.max(DEFAULT_MAX_SPEAKERS), Some(count)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::model::EngineBuild;

    const FORBIDDEN_FLAGS: [&str; 4] = ["--auto-download", "-hfr", "--hf-repo", "--cache-dir"];
    const MODEL_FLAGS: [&str; 9] = [
        "-m",
        "--model",
        "--diarize-model",
        "--lid-model",
        "-am",
        "--aligner-model",
        "--punc-model",
        "--truecase-model",
        "--titanet-model",
    ];

    fn engine(build: EngineBuild, args: &[&str]) -> ResolvedEngine {
        ResolvedEngine {
            build,
            executable: PathBuf::from("/tools/crispasr-vulkan/x/crispasr"),
            args: args.iter().map(|arg| arg.to_string()).collect(),
            managed: false,
            version_hint: None,
        }
    }

    fn arguments(engine: &ResolvedEngine, speakers: SpeakerMode, hotwords: bool) -> Vec<String> {
        let model = PathBuf::from("/tools/models/gigaam.gguf");
        let wav = PathBuf::from("/tools/work/a/audio.wav");
        let out_base = PathBuf::from("/tools/work/a/result");
        let vad = PathBuf::from("/tools/models/vad.bin");
        let embedder = PathBuf::from("/tools/models/wespeaker.gguf");
        let words = PathBuf::from("/tools/work/a/hotwords.txt");
        EngineRequest {
            engine,
            backend: "gigaam-mlv2",
            model: &model,
            wav: &wav,
            out_base: &out_base,
            language: "ru",
            threads: 8,
            vad: &vad,
            speakers,
            embedder: Some(&embedder),
            hotwords: hotwords.then_some(words.as_path()),
        }
        .arguments()
    }

    fn value_after<'a>(args: &'a [String], flag: &str) -> &'a str {
        let index = args.iter().position(|arg| arg == flag).unwrap();
        &args[index + 1]
    }

    #[test]
    fn vad_json_and_foxnose_with_a_cap() {
        let engine = engine(EngineBuild::Gpu, &[]);
        let args = arguments(&engine, SpeakerMode::Auto { max: 12 }, false);
        for flag in ["--vad", "-ojf", "-pp"] {
            assert!(args.iter().any(|arg| arg == flag), "{flag}");
        }
        assert_eq!(value_after(&args, "--backend"), "gigaam-mlv2");
        assert_eq!(value_after(&args, "-l"), "ru");
        assert_eq!(value_after(&args, "-t"), "8");
        assert_eq!(value_after(&args, "-of"), "/tools/work/a/result");
        assert_eq!(value_after(&args, "--diarize-method"), "foxnose");
        assert_eq!(value_after(&args, "--diarize-max-speakers"), "12");
        assert!(!args.contains(&"--diarize-num-speakers".to_string()));
    }

    #[test]
    fn a_pinned_speaker_count_is_passed_and_the_cap_never_drops_below_it() {
        let engine = engine(EngineBuild::Cpu, &[]);
        let args = arguments(&engine, SpeakerMode::Exact { count: 3 }, false);
        assert_eq!(value_after(&args, "--diarize-num-speakers"), "3");
        assert_eq!(value_after(&args, "--diarize-max-speakers"), "8");
        let args = arguments(&engine, SpeakerMode::Exact { count: 12 }, false);
        assert_eq!(value_after(&args, "--diarize-max-speakers"), "12");
    }

    #[test]
    fn no_speakers_means_no_diarization_flags() {
        let engine = engine(EngineBuild::Gpu, &[]);
        let args = arguments(&engine, SpeakerMode::Off, false);
        assert!(!args.iter().any(|arg| arg.starts_with("--diarize")));
    }

    #[test]
    fn hotwords_are_passed_only_when_asked_for() {
        let engine = engine(EngineBuild::Gpu, &[]);
        let with = arguments(&engine, SpeakerMode::Off, true);
        assert_eq!(
            value_after(&with, "--hotwords-file"),
            "/tools/work/a/hotwords.txt"
        );
        let without = arguments(&engine, SpeakerMode::Off, false);
        assert!(!without.contains(&"--hotwords-file".to_string()));
    }

    #[test]
    fn the_builds_extra_arguments_come_last() {
        let engine = engine(EngineBuild::Cpu, &["--gpu-backend", "cpu"]);
        let args = arguments(&engine, SpeakerMode::Auto { max: 8 }, false);
        assert_eq!(&args[args.len() - 2..], ["--gpu-backend", "cpu"]);
    }

    #[test]
    fn extra_arguments_that_are_not_a_known_gpu_backend_never_reach_the_engine() {
        let engine = engine(EngineBuild::Gpu, &["--auto-download", "--hf-repo", "a/b"]);
        let args = arguments(&engine, SpeakerMode::Off, false);
        for forbidden in FORBIDDEN_FLAGS {
            assert!(!args.iter().any(|arg| arg == forbidden), "{forbidden}");
        }
        assert!(!args.iter().any(|arg| arg == "a/b"));
    }

    #[test]
    fn no_command_lets_the_engine_download_or_look_up_a_model() {
        let engine = engine(EngineBuild::Gpu, &["--gpu-backend", "cpu"]);
        for speakers in [
            SpeakerMode::Off,
            SpeakerMode::Auto { max: 8 },
            SpeakerMode::Exact { count: 2 },
        ] {
            for hotwords in [false, true] {
                let args = arguments(&engine, speakers, hotwords);
                for forbidden in FORBIDDEN_FLAGS {
                    assert!(!args.iter().any(|arg| arg == forbidden), "{forbidden}");
                }
                for flag in MODEL_FLAGS {
                    for (index, arg) in args.iter().enumerate() {
                        if arg == flag {
                            assert_ne!(args[index + 1], "auto", "{flag}");
                        }
                    }
                }
            }
        }
    }
}
