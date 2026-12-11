use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::catalog::{CatalogLayer, CompanionRole, EngineBuild};
use super::run::ProcessKind;

/// How the tools folder was chosen, first match wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolsDirSource {
    /// The module's own setting.
    Setting,
    /// `HOMEDECK_TRANSCRIBE_TOOLS`.
    HomedeckEnv,
    /// `TRANSCRIBE_TOOLS`, the standalone tool's variable.
    LegacyEnv,
    /// `~/tools/transcribe`.
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineStatus {
    pub build: EngineBuild,
    pub executable: Option<String>,
    pub version: Option<String>,
    /// Installed by the updater, or found in a folder set up by hand.
    pub managed: bool,
    pub previous_version: Option<String>,
    /// Backend names from `--list-backends-json`; empty when the engine could not be run.
    pub backends: Vec<String>,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalTool {
    pub path: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelStatus {
    pub id: String,
    pub title: String,
    pub layer: CatalogLayer,
    pub file: String,
    pub present: bool,
    pub size_bytes: Option<u64>,
    /// Languages it serves; `None` is every language.
    pub languages: Option<Vec<String>>,
    pub hotwords: bool,
    pub license: String,
    pub approx_ram_mb: u32,
    /// The installed engine lists its backend.
    pub compatible: bool,
    /// Why it cannot be used, as a stable code: `not_installed`, `engine_missing`,
    /// `backend_unknown`, `engine_too_old`.
    pub problem: Option<String>,
    pub has_previous: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionStatus {
    pub id: String,
    pub role: CompanionRole,
    pub title: String,
    pub layer: CatalogLayer,
    pub file: String,
    pub present: bool,
    pub size_bytes: Option<u64>,
    pub license: String,
}

/// Everything the module shows about its tools, read without network access.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolsStatus {
    pub tools_dir: String,
    pub tools_dir_source: ToolsDirSource,
    /// The engine cannot open a path with non-ASCII characters; the work folder must have
    /// none.
    pub tools_dir_ascii: bool,
    pub engines: Vec<EngineStatus>,
    pub models: Vec<ModelStatus>,
    pub companions: Vec<CompanionStatus>,
    pub ffmpeg: ExternalTool,
    pub ffprobe: ExternalTool,
    /// The Chromium-based browser that prints the PDF, if one was found.
    pub pdf_browser: Option<String>,
    /// Language → model id that a run would use, after the person's choices.
    pub effective_models: BTreeMap<String, String>,
    pub catalog_problems: Vec<String>,
    pub logical_cpus: u32,
    pub total_memory_bytes: Option<u64>,
    pub available_memory_bytes: Option<u64>,
    /// Ready to transcribe: an engine, at least one compatible model, the VAD model,
    /// ffmpeg and ffprobe.
    pub ready: bool,
}

/// One process working for a job, with its load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessLoad {
    pub job: usize,
    pub pid: u32,
    pub kind: ProcessKind,
    pub cpu_percent: Option<f32>,
    pub memory_bytes: Option<u64>,
}

/// One reading of the machine's load while a run works.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResourceSample {
    pub at_unix_ms: i64,
    /// The whole machine, 0..=100.
    pub cpu_percent: Option<f32>,
    pub logical_cpus: u32,
    pub memory_total_bytes: Option<u64>,
    pub memory_available_bytes: Option<u64>,
    /// Windows only, 0..=100: the busiest engine of the GPU.
    pub gpu_percent: Option<f32>,
    pub gpu_memory_bytes: Option<u64>,
    pub processes: Vec<ProcessLoad>,
}

/// A short fragment of one recording through several models, to choose between them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompareOptions {
    pub input: std::path::PathBuf,
    pub language: String,
    pub start_secs: u32,
    pub fragment_secs: u32,
    /// Model ids; empty means every installed, compatible model that speaks the language.
    pub models: Vec<String>,
    pub device: super::options::Device,
    pub track: u32,
    pub speech_detection: super::options::SpeechDetection,
    pub clean_audio: bool,
    pub tools_dir: Option<std::path::PathBuf>,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            input: std::path::PathBuf::new(),
            language: String::new(),
            start_secs: 0,
            fragment_secs: 90,
            models: Vec::new(),
            device: super::options::Device::Auto,
            track: 0,
            speech_detection: super::options::SpeechDetection::Standard,
            clean_audio: false,
            tools_dir: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareResult {
    pub model_id: String,
    pub model_title: String,
    pub ok: bool,
    pub elapsed_secs: f64,
    /// Audio seconds per second of work.
    pub speed: Option<f64>,
    /// The fragment's text, one line per phrase with its time.
    pub text: String,
    pub segments: usize,
    pub error_code: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CompareEvent {
    Started {
        index: usize,
        total: usize,
        model_id: String,
    },
    Finished {
        index: usize,
        total: usize,
        result: CompareResult,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareReport {
    pub input: String,
    pub language: String,
    pub start_secs: u32,
    pub fragment_secs: u32,
    pub results: Vec<CompareResult>,
    pub cancelled: bool,
}
