//! The recording on disk: finding it safely, measuring it, and turning it into the one shape
//! the engine reads (spec F-TR-3): mono, 16 kHz, 16-bit WAV. The arguments are the ones
//! homedeck-transcribe's extraction builds (`media.rs`, `extract_spec`).

use std::path::{Component, Path, PathBuf};

use tokio_util::sync::CancellationToken;

use crate::config::{EngineConfig, PROBE_TIMEOUT, TOOL_TIMEOUT};
use crate::process::{self, RunEnd};

#[derive(Debug, thiserror::Error)]
pub(crate) enum MediaError {
    #[error("the recording is missing or is not a plain file")]
    Missing,
    #[error("the recording could not be converted: {0}")]
    Convert(String),
    #[error("cancelled")]
    Cancelled,
}

/// A job's `file_path` is relative to the archive root with `/` separators. It is data from
/// the bus: plain names only, and no link on the way (invariant I7).
pub(crate) fn resolve(archive_root: &Path, file_path: &str) -> Result<PathBuf, MediaError> {
    // `Path::components` drops a `.` in the middle, so the raw text is checked first.
    let plain = file_path
        .split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..");
    if !plain || file_path.contains('\\') || file_path.contains('\0') {
        return Err(MediaError::Missing);
    }
    let mut full = archive_root.to_path_buf();
    for component in Path::new(file_path).components() {
        match component {
            Component::Normal(name) => full.push(name),
            _ => return Err(MediaError::Missing),
        }
        let metadata = std::fs::symlink_metadata(&full).map_err(|_| MediaError::Missing)?;
        if metadata.file_type().is_symlink() {
            return Err(MediaError::Missing);
        }
    }
    let metadata = std::fs::symlink_metadata(&full).map_err(|_| MediaError::Missing)?;
    if metadata.is_file() {
        Ok(full)
    } else {
        Err(MediaError::Missing)
    }
}

/// The length of the recording in seconds, from `ffprobe`; `None` when it cannot say.
pub(crate) async fn probe_duration(config: &EngineConfig, source: &Path) -> Option<f64> {
    let args: Vec<String> = [
        "-v",
        "error",
        "-select_streams",
        "a",
        "-show_entries",
        "format=duration:stream=index",
        "-of",
        "json",
    ]
    .into_iter()
    .map(str::to_string)
    .chain([source.to_string_lossy().into_owned()])
    .collect();
    let stdout = process::output(&config.ffprobe, &args, PROBE_TIMEOUT)
        .await
        .ok()?;
    let text = String::from_utf8_lossy(&stdout);
    let (start, end) = (text.find('{')?, text.rfind('}')?);
    let value: serde_json::Value = serde_json::from_str(text.get(start..=end)?).ok()?;
    let duration = match value.get("format")?.get("duration")? {
        serde_json::Value::String(text) => text.trim().parse::<f64>().ok()?,
        serde_json::Value::Number(number) => number.as_f64()?,
        _ => return None,
    };
    (duration.is_finite() && duration >= 0.0).then_some(duration)
}

/// A temporary folder removed when it goes out of scope, even on an early return.
pub(crate) struct WorkDir(PathBuf);

impl WorkDir {
    pub(crate) async fn create(base: &Path) -> std::io::Result<Self> {
        let path = base.join(format!(
            "transcriber-{}",
            server_common::ids::new_event_id().to_ascii_lowercase()
        ));
        tokio::fs::create_dir_all(&path).await?;
        Ok(Self(path))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!(%error, "could not remove a temporary folder");
        }
    }
}

/// Extracts the first audio track as 16 kHz mono WAV: for an OGG/Opus voice message, a
/// video note (its sound) or any audio file alike.
pub(crate) async fn to_wav(
    config: &EngineConfig,
    source: &Path,
    target: &Path,
    cancel: &CancellationToken,
) -> Result<(), MediaError> {
    let args: Vec<String> = ["-nostdin", "-v", "error", "-y", "-i"]
        .into_iter()
        .map(str::to_string)
        .chain([source.to_string_lossy().into_owned()])
        .chain(
            [
                "-map",
                "0:a:0",
                "-vn",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-c:a",
                "pcm_s16le",
            ]
            .into_iter()
            .map(str::to_string),
        )
        .chain([target.to_string_lossy().into_owned()])
        .collect();
    match process::run(&config.ffmpeg, &args, TOOL_TIMEOUT, cancel).await {
        Ok(RunEnd::Success) => Ok(()),
        Ok(RunEnd::Cancelled) => Err(MediaError::Cancelled),
        Ok(RunEnd::TimedOut) => Err(MediaError::Convert("ffmpeg timed out".to_string())),
        Ok(RunEnd::Failed(reason)) => Err(MediaError::Convert(format!("ffmpeg {reason}"))),
        Err(error) => Err(MediaError::Convert(format!("cannot run ffmpeg: {error}"))),
    }
}

#[cfg(test)]
mod tests;
