use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const MAX_PARALLEL: u32 = 10;
pub const DEFAULT_MAX_SPEAKERS: u32 = 8;
pub const SETTINGS_SCHEMA_VERSION: u32 = 1;

/// A document a run can write for each recording. The engine's log is always written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    Markdown,
    Text,
    Pdf,
    Json,
}

impl OutputFormat {
    pub const ALL: [OutputFormat; 4] = [
        OutputFormat::Markdown,
        OutputFormat::Text,
        OutputFormat::Pdf,
        OutputFormat::Json,
    ];
}

/// The language of the labels inside the documents ("Speaker 1" or "Спикер 1"), not of
/// the recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentLanguage {
    #[default]
    En,
    Ru,
}

/// `Auto` runs the GPU build and repeats a failed recording on the CPU build.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Device {
    #[default]
    Auto,
    Cpu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SpeakerMode {
    /// The engine counts the speakers itself, up to `max`.
    Auto { max: u32 },
    /// Exactly `count` people speak.
    Exact { count: u32 },
    /// Speakers are not told apart.
    Off,
}

impl Default for SpeakerMode {
    fn default() -> Self {
        SpeakerMode::Auto {
            max: DEFAULT_MAX_SPEAKERS,
        }
    }
}

/// How the engine finds speech before it recognises it (its voice activity detection).
/// Only what it finds is recognised, so a passage it misses is missing from the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechDetection {
    /// No detection: the whole recording is read in overlapping fixed chunks. Nothing is
    /// skipped as silence, at the cost of time and of words invented over music or noise.
    Off,
    /// Keeps quiet and short speech and pads every passage: for soft or distant voices.
    Sensitive,
    /// The engine's own settings.
    #[default]
    Standard,
    /// Passes over weak sound: for noise and music the engine would turn into words.
    Strict,
}

/// A different language or audio track for one recording of a run.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FileOverride {
    /// The recording, as [`crate::DiscoveredInput::path`] names it.
    pub path: PathBuf,
    pub language: Option<String>,
    pub track: Option<u32>,
}

/// One run: what to transcribe, how, and where the results go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TranscribeOptions {
    /// Files and folders as the person gave them. A folder is searched for recordings.
    pub inputs: Vec<PathBuf>,
    /// Search the subfolders of a given folder too.
    pub recursive: bool,
    /// ISO 639-1, two lowercase letters. The engine does not detect it.
    pub language: String,
    pub overrides: Vec<FileOverride>,
    /// A catalog model id; `None` picks one per language.
    pub model: Option<String>,
    pub speakers: SpeakerMode,
    /// Audio track number, from 0.
    pub track: u32,
    /// Names and terms, one per line, for a model that takes them.
    pub hotwords_file: Option<PathBuf>,
    pub speech_detection: SpeechDetection,
    /// Filter the extracted audio for speech (rumble cut, noise reduced, loudness
    /// levelled) before the engine reads it.
    pub clean_audio: bool,
    pub device: Device,
    pub formats: BTreeSet<OutputFormat>,
    pub document_language: DocumentLanguage,
    /// Where the results go. `None` is refused by the runner: the front end fills in the
    /// Desktop.
    pub destination: Option<PathBuf>,
    /// Recordings transcribed at the same time, 1..=[`MAX_PARALLEL`].
    pub parallel: u32,
    /// CPU threads one engine process may use. `None` shares the logical CPUs evenly
    /// between the parallel jobs.
    pub threads_per_job: Option<u32>,
    /// The tools folder. `None` resolves it (see [`crate::ToolsDirSource`]).
    pub tools_dir: Option<PathBuf>,
}

impl Default for TranscribeOptions {
    fn default() -> Self {
        Self {
            inputs: Vec::new(),
            recursive: true,
            language: String::new(),
            overrides: Vec::new(),
            model: None,
            speakers: SpeakerMode::default(),
            track: 0,
            hotwords_file: None,
            speech_detection: SpeechDetection::Standard,
            clean_audio: false,
            device: Device::Auto,
            formats: OutputFormat::ALL.into_iter().collect(),
            document_language: DocumentLanguage::En,
            destination: None,
            parallel: 1,
            threads_per_job: None,
            tools_dir: None,
        }
    }
}

/// What the module remembers between runs, in `transcribe.json` beside the settings file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TranscribeSettings {
    pub schema_version: u32,
    pub tools_dir: Option<PathBuf>,
    pub language: String,
    /// The person's choice of model per language; outranks every catalog layer.
    pub model_preferences: BTreeMap<String, String>,
    pub speakers: SpeakerMode,
    pub speech_detection: SpeechDetection,
    pub clean_audio: bool,
    pub device: Device,
    pub formats: BTreeSet<OutputFormat>,
    pub recursive: bool,
    pub parallel: u32,
    pub threads_per_job: Option<u32>,
    /// `None` is the Desktop.
    pub destination: Option<PathBuf>,
}

impl Default for TranscribeSettings {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            tools_dir: None,
            language: "ru".to_string(),
            model_preferences: BTreeMap::new(),
            speakers: SpeakerMode::default(),
            speech_detection: SpeechDetection::Standard,
            clean_audio: false,
            device: Device::Auto,
            formats: OutputFormat::ALL.into_iter().collect(),
            recursive: true,
            parallel: 1,
            threads_per_job: None,
            destination: None,
        }
    }
}
