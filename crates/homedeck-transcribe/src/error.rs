use std::path::PathBuf;

/// Stable codes the interface translates. A job's failure carries one in
/// [`crate::JobResult::error_code`]; a refused run carries one through
/// [`TranscribeError::code`].
pub mod code {
    pub const NO_INPUTS: &str = "no_inputs";
    pub const BAD_LANGUAGE: &str = "bad_language";
    pub const UNKNOWN_MODEL: &str = "unknown_model";
    pub const MODEL_NO_LANGUAGE: &str = "model_no_language";
    pub const NO_MODEL_FOR_LANGUAGE: &str = "no_model_for_language";
    pub const MODEL_NOT_INSTALLED: &str = "model_not_installed";
    pub const MODEL_INCOMPATIBLE: &str = "model_incompatible";
    pub const ENGINE_MISSING: &str = "engine_missing";
    pub const FFMPEG_MISSING: &str = "ffmpeg_missing";
    pub const COMPANION_MISSING: &str = "companion_missing";
    pub const NON_ASCII_TOOLS: &str = "non_ascii_tools";
    pub const NO_DESTINATION: &str = "no_destination";
    pub const DESTINATION: &str = "destination";
    pub const BAD_PARALLEL: &str = "bad_parallel";
    pub const HOTWORDS_MISSING: &str = "hotwords_missing";
    pub const NOT_MEDIA: &str = "not_media";
    pub const NO_AUDIO: &str = "no_audio";
    pub const TOO_LONG: &str = "too_long";
    pub const EXTRACT_FAILED: &str = "extract_failed";
    pub const ENGINE_FAILED: &str = "engine_failed";
    pub const BAD_ENGINE_OUTPUT: &str = "bad_engine_output";
    pub const WRITE_FAILED: &str = "write_failed";
    pub const CANCELLED: &str = "cancelled";
    pub const IO: &str = "io";
}

/// Codes for problems that do not stop a run or a job.
pub mod warning {
    pub const LOW_MEMORY: &str = "low_memory";
    pub const PDF_NO_BROWSER: &str = "pdf_no_browser";
    pub const PDF_FAILED: &str = "pdf_failed";
    pub const GPU_FAILED_RETRIED_ON_CPU: &str = "gpu_failed_retried_on_cpu";
    pub const HOTWORDS_IGNORED: &str = "hotwords_ignored";
    pub const KEEP_AWAKE_UNAVAILABLE: &str = "keep_awake_unavailable";
    pub const NO_CPU_BUILD: &str = "no_cpu_build";
}

/// Why a run, a plan or a comparison was refused before any work started.
#[derive(Debug, thiserror::Error)]
pub enum TranscribeError {
    #[error("nothing to transcribe: no recording was found in what was given")]
    NoInputs,

    #[error("a language is two lowercase Latin letters, such as ru; got {0:?}")]
    BadLanguage(String),

    #[error("no model with id {0:?} in the catalog")]
    UnknownModel(String),

    #[error("{model} does not support the language {language:?}")]
    ModelNoLanguage { model: String, language: String },

    #[error("no installed, compatible model supports the language {0:?}")]
    NoModelForLanguage(String),

    #[error("the model file is not installed: {0}")]
    ModelNotInstalled(PathBuf),

    #[error("{model} cannot run with the installed engine: {reason}")]
    ModelIncompatible { model: String, reason: String },

    #[error("the transcription engine is not installed in {0}")]
    EngineMissing(PathBuf),

    #[error("{0} was not found: install ffmpeg (it brings ffprobe) and put it on PATH")]
    FfmpegMissing(&'static str),

    #[error("a model the engine needs beside the recognition model is missing: {0}")]
    CompanionMissing(PathBuf),

    #[error("the tools folder {0} contains non-Latin characters, which the engine cannot open")]
    NonAsciiTools(PathBuf),

    #[error("no destination folder was given")]
    NoDestination,

    #[error("cannot use {path} as the destination: {reason}")]
    Destination { path: PathBuf, reason: String },

    #[error("parallel jobs must be between 1 and {max}; got {got}")]
    BadParallel { got: u32, max: u32 },

    #[error("the hotwords file does not exist: {0}")]
    HotwordsMissing(PathBuf),

    #[error("cancelled")]
    Cancelled,

    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
}

impl TranscribeError {
    pub fn code(&self) -> &'static str {
        match self {
            TranscribeError::NoInputs => code::NO_INPUTS,
            TranscribeError::BadLanguage(_) => code::BAD_LANGUAGE,
            TranscribeError::UnknownModel(_) => code::UNKNOWN_MODEL,
            TranscribeError::ModelNoLanguage { .. } => code::MODEL_NO_LANGUAGE,
            TranscribeError::NoModelForLanguage(_) => code::NO_MODEL_FOR_LANGUAGE,
            TranscribeError::ModelNotInstalled(_) => code::MODEL_NOT_INSTALLED,
            TranscribeError::ModelIncompatible { .. } => code::MODEL_INCOMPATIBLE,
            TranscribeError::EngineMissing(_) => code::ENGINE_MISSING,
            TranscribeError::FfmpegMissing(_) => code::FFMPEG_MISSING,
            TranscribeError::CompanionMissing(_) => code::COMPANION_MISSING,
            TranscribeError::NonAsciiTools(_) => code::NON_ASCII_TOOLS,
            TranscribeError::NoDestination => code::NO_DESTINATION,
            TranscribeError::Destination { .. } => code::DESTINATION,
            TranscribeError::BadParallel { .. } => code::BAD_PARALLEL,
            TranscribeError::HotwordsMissing(_) => code::HOTWORDS_MISSING,
            TranscribeError::Cancelled => code::CANCELLED,
            TranscribeError::Io { .. } => code::IO,
        }
    }
}

pub type Result<T> = std::result::Result<T, TranscribeError>;

#[cfg(test)]
mod tests;
