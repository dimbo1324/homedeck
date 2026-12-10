use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

#[derive(Debug, Args)]
pub(crate) struct TranscribeArgs {
    #[command(subcommand)]
    pub command: TranscribeCommand,
}

#[derive(Debug, Subcommand)]
pub(crate) enum TranscribeCommand {
    /// Transcribe recordings into Markdown, text, PDF and JSON. Give files, or folders
    /// to search for MP3, MP4, M4A, WAV and MKV. Local only.
    Run(TranscribeRunArgs),
    /// Show the tools folder, the engine, the models and whether a run can start. Local
    /// only.
    Status(TranscribeToolsArgs),
    /// Ask GitHub and Hugging Face whether a newer engine, model or catalog is published;
    /// with --apply, download, verify and install it. The only command here that reaches
    /// the network.
    Updates(TranscribeUpdatesArgs),
    /// Put back the engine build or model file the last update replaced.
    Rollback(TranscribeRollbackArgs),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum TranscribeFormat {
    Md,
    Txt,
    Pdf,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum DocumentLanguageArg {
    En,
    Ru,
}

#[derive(Debug, Args)]
pub(crate) struct TranscribeRunArgs {
    /// Recordings, or folders to search for them.
    #[arg(required = true, value_name = "PATH")]
    pub paths: Vec<PathBuf>,

    /// The language spoken, as two letters (ru, en, de, es, pt, ...). The engine does not
    /// guess it.
    #[arg(short = 'l', long, value_name = "CODE")]
    pub language: String,

    /// A catalog model id instead of the one chosen for the language.
    #[arg(long, value_name = "ID")]
    pub model: Option<String>,

    /// Exactly this many people speak.
    #[arg(long, value_name = "N", conflicts_with_all = ["max_speakers", "no_speakers"])]
    pub speakers: Option<u32>,

    /// The most speakers to look for when counting them (default 8).
    #[arg(long, value_name = "N", conflicts_with = "no_speakers")]
    pub max_speakers: Option<u32>,

    /// Do not tell speakers apart.
    #[arg(long)]
    pub no_speakers: bool,

    /// The audio track to use, from 0.
    #[arg(long, value_name = "N", default_value_t = 0)]
    pub track: u32,

    /// Names and terms, one per line, for a model that takes them.
    #[arg(long, value_name = "FILE")]
    pub hotwords: Option<PathBuf>,

    /// Use the processor only, never the GPU.
    #[arg(long)]
    pub cpu: bool,

    /// The folder results go into. Default: the Desktop.
    #[arg(long, value_name = "DIR")]
    pub out: Option<PathBuf>,

    /// Recordings transcribed at the same time, 1 to 10.
    #[arg(short = 'j', long, value_name = "N", default_value_t = 1)]
    pub jobs: u32,

    /// Processor threads per recording. Default: shared evenly.
    #[arg(long, value_name = "N")]
    pub threads: Option<u32>,

    /// Documents to write (comma-separated). Default: all four.
    #[arg(long, value_name = "FORMAT", value_delimiter = ',', value_enum)]
    pub formats: Vec<TranscribeFormat>,

    /// Search only the folders given, not their subfolders.
    #[arg(long)]
    pub no_recursive: bool,

    /// The language of the labels inside the documents.
    #[arg(long, value_enum, default_value = "en")]
    pub document_language: DocumentLanguageArg,

    /// The tools folder (engine, models). Default: the saved setting, then
    /// HOMEDECK_TRANSCRIBE_TOOLS, then TRANSCRIBE_TOOLS, then ~/tools/transcribe.
    #[arg(long, value_name = "DIR")]
    pub tools: Option<PathBuf>,

    /// Show what would be transcribed, where, and with which model; do nothing.
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Args)]
pub(crate) struct TranscribeToolsArgs {
    /// The tools folder. Default: as for `run`.
    #[arg(long, value_name = "DIR")]
    pub tools: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub(crate) struct TranscribeUpdatesArgs {
    /// The tools folder. Default: as for `run`.
    #[arg(long, value_name = "DIR")]
    pub tools: Option<PathBuf>,

    /// Install everything that is newer or missing, after verifying each file.
    #[arg(long)]
    pub apply: bool,
}

#[derive(Debug, Args)]
pub(crate) struct TranscribeRollbackArgs {
    /// `engine-gpu`, `engine-cpu`, or a model's catalog id.
    #[arg(value_name = "TARGET")]
    pub target: String,

    /// The tools folder. Default: as for `run`.
    #[arg(long, value_name = "DIR")]
    pub tools: Option<PathBuf>,
}
