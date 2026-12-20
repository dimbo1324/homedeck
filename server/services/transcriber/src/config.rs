//! Where the engine, ffmpeg and the models are, from the environment.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::bail;
use server_common::machine::{self, Machine};

/// Threads left to the other services while a recording is transcribed on the processor.
const KEEP_THREADS: usize = 2;

fn path_var(name: &str, default: &str) -> PathBuf {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map_or_else(|| PathBuf::from(default), PathBuf::from)
}

fn text_var(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
}

#[derive(Debug, Clone)]
pub(crate) struct EngineConfig {
    pub(crate) crispasr: PathBuf,
    pub(crate) ffmpeg: PathBuf,
    pub(crate) ffprobe: PathBuf,
    /// GGUF and GGML files the owner placed here; the container has no network.
    pub(crate) models_dir: PathBuf,
    /// GigaAM-Multilingual for Russian (`TRANSCRIBER_MODEL_RU`).
    pub(crate) russian_model: String,
    /// Whisper for everything else (`TRANSCRIBER_MODEL_GENERAL`).
    pub(crate) general_model: String,
    /// Silero VAD (`TRANSCRIBER_VAD_MODEL`).
    pub(crate) vad_model: String,
    pub(crate) threads: u32,
    pub(crate) temp_dir: PathBuf,
}

impl EngineConfig {
    pub(crate) fn from_env(models_dir: &Path) -> anyhow::Result<Self> {
        let ffmpeg = path_var("FFMPEG_BIN", "/usr/bin/ffmpeg");
        let ffprobe = std::env::var("FFPROBE_BIN")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map_or_else(
                || {
                    ffmpeg.with_file_name(if cfg!(windows) {
                        "ffprobe.exe"
                    } else {
                        "ffprobe"
                    })
                },
                PathBuf::from,
            );
        let threads: u32 = match std::env::var("TRANSCRIBER_THREADS")
            .ok()
            .filter(|value| !value.trim().is_empty())
        {
            Some(value) => value
                .trim()
                .parse()
                .map_err(|_| anyhow::anyhow!("TRANSCRIBER_THREADS is not a number"))?,
            None => default_threads(machine::current()),
        };
        if threads == 0 {
            bail!("TRANSCRIBER_THREADS must be at least 1");
        }
        Ok(Self {
            crispasr: path_var("CRISPASR_BIN", "/opt/crispasr/crispasr"),
            ffmpeg,
            ffprobe,
            models_dir: models_dir.to_path_buf(),
            russian_model: text_var(
                "TRANSCRIBER_MODEL_RU",
                "gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf",
            ),
            general_model: text_var("TRANSCRIBER_MODEL_GENERAL", DEFAULT_GENERAL_MODEL),
            vad_model: text_var("TRANSCRIBER_VAD_MODEL", "ggml-silero-v6.2.0.bin"),
            threads,
            temp_dir: path_var(
                "TRANSCRIBER_TMP_DIR",
                &std::env::temp_dir().to_string_lossy(),
            ),
        })
    }
}

/// The general model of both machine profiles (`deploy/machines/`): turbo decodes several
/// times faster than large-v3 at nearly its accuracy, which matters most without a card.
pub(crate) const DEFAULT_GENERAL_MODEL: &str = "ggml-large-v3-turbo-q5_0.bin";

/// The engine's threads when `TRANSCRIBER_THREADS` is not set: what the machine (or the
/// container's share of it) has, less [`KEEP_THREADS`].
pub(crate) fn default_threads(machine: &Machine) -> u32 {
    u32::try_from(machine.worker_threads(KEEP_THREADS)).unwrap_or(u32::MAX)
}

pub(crate) const TOOL_TIMEOUT: Duration = Duration::from_secs(10 * 60);
pub(crate) const PROBE_TIMEOUT: Duration = Duration::from_secs(60);
pub(crate) const ENGINE_MIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
pub(crate) const ENGINE_MAX_TIMEOUT: Duration = Duration::from_secs(3 * 3600);

#[cfg(test)]
mod tests;
