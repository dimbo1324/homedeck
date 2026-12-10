use serde::{Deserialize, Serialize};

use super::options::Device;

pub const REPORT_SCHEMA_VERSION: u32 = 1;

/// The file extensions a folder is searched for, lowercase, without the dot.
pub const MEDIA_EXTENSIONS: [&str; 5] = ["mp3", "mp4", "m4a", "wav", "mkv"];

/// The longest recording a 16 kHz mono 16-bit WAV can hold: the RIFF size field is 32 bits.
/// Longer recordings are refused; cutting one would renumber its speakers.
pub const MAX_DURATION_SECS: u64 = (u32::MAX as u64 - 44) / 32_000;

/// Why a given path will not be transcribed. Each has a stable code for the interface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum InputProblem {
    NotFound,
    /// A link: never followed (invariant I7).
    Link,
    UnsupportedExtension,
    /// ffprobe could not read it.
    NotMedia,
    /// No audio track with the requested number.
    NoAudio {
        track: u32,
    },
    TooLong {
        duration_secs: f64,
        max_secs: u64,
    },
    Unreadable {
        reason: String,
    },
}

/// One recording a run would transcribe, or a path it will not, with the reason.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscoveredInput {
    /// Absolute, without Windows' `\\?\` prefix.
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub duration_secs: Option<f64>,
    pub audio_tracks: Option<u32>,
    pub problem: Option<InputProblem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Discovery {
    /// Recordings in a stable order: the given order, a folder's files sorted by path.
    pub inputs: Vec<DiscoveredInput>,
    /// Folders given that were searched, for the interface to say so.
    pub searched_folders: Vec<String>,
}

/// One recording's place in a run, fixed before any work starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobPlan {
    /// 0-based, in run order.
    pub job: usize,
    pub source: String,
    pub name: String,
    pub output_folder: String,
    pub size_bytes: u64,
    pub duration_secs: Option<f64>,
    pub language: String,
    pub track: u32,
    pub model_id: String,
    pub model_title: String,
}

/// What a run would do, without doing it: the front end's preview and the CLI's dry run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunPlan {
    /// The common folder of a run with several recordings; `None` for one recording.
    pub batch_folder: Option<String>,
    pub jobs: Vec<JobPlan>,
    /// Inputs that will not be transcribed, with the reason.
    pub rejected: Vec<DiscoveredInput>,
    pub forecast: MemoryForecast,
    pub threads_per_job: u32,
    /// Problems that do not stop the run, as stable codes (see [`crate::warning`]).
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MemoryForecast {
    /// The heaviest model's working set times the parallel jobs.
    pub needed_bytes: u64,
    pub available_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    /// `false` when the forecast exceeds what is free: a warning, never a refusal.
    pub fits: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Queued,
    ExtractingAudio,
    LoadingModel,
    DetectingSpeech,
    Recognising,
    SeparatingSpeakers,
    RetryingOnCpu,
    WritingDocuments,
    PrintingPdf,
    Done,
    Failed,
    Skipped,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessKind {
    Ffmpeg,
    Engine,
    Browser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Info,
    Warning,
    Error,
}

/// The run's whole progress, recomputed after every change and weighted by duration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Overall {
    /// 0..=100.
    pub done_percent: f32,
    pub elapsed_secs: u64,
    /// `None` until enough has been processed to estimate.
    pub eta_secs: Option<u64>,
    pub jobs_total: usize,
    pub jobs_done: usize,
    pub jobs_failed: usize,
    pub jobs_running: usize,
}

/// Everything a run reports while it works, in order. A front end needs nothing else to
/// draw the console.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TranscribeEvent {
    /// First, before any job starts.
    Planned {
        plan: RunPlan,
    },
    /// A job entered a stage. `pid` is the process now working for it, if any.
    Stage {
        job: usize,
        stage: Stage,
        pid: Option<u32>,
        process: Option<ProcessKind>,
    },
    /// Progress within the job, 0..=100, and the audio covered so far.
    Progress {
        job: usize,
        percent: f32,
        processed_secs: Option<f64>,
    },
    /// A line for the console: a recognised phrase, a stage note, a warning. At most
    /// [`crate::MAX_LOG_MESSAGE_CHARS`] characters.
    Log {
        job: Option<usize>,
        level: LogLevel,
        at_unix_ms: i64,
        message: String,
    },
    JobFinished {
        result: JobResult,
    },
    /// Throttled to a few per second.
    Overall {
        overall: Overall,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Done,
    Failed,
    Skipped,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputKind {
    Markdown,
    Text,
    Pdf,
    Json,
    Log,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputFile {
    pub kind: OutputKind,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobResult {
    pub job: usize,
    pub status: JobStatus,
    pub outputs: Vec<OutputFile>,
    /// Stable code for the interface (see [`crate::code`]); `error` is the detail.
    pub error_code: Option<String>,
    pub error: Option<String>,
    /// Problems that did not fail the job, such as a PDF that could not be printed.
    pub warnings: Vec<String>,
    pub device_used: Option<Device>,
    pub elapsed_secs: f64,
    pub duration_secs: Option<f64>,
    pub speakers: Option<u32>,
    pub segments: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscribeReport {
    pub schema_version: u32,
    /// UTC, `YYYY-MM-DDTHH:MM:SSZ`.
    pub started_utc: String,
    pub finished_utc: String,
    pub batch_folder: Option<String>,
    pub jobs: Vec<JobResult>,
    pub cancelled: bool,
}
