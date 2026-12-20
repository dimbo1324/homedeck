//! One CrispASR run. The arguments are those homedeck-transcribe's `engine/command.rs`
//! builds for a recording without speaker separation: explicit local paths only, so the
//! engine never looks a model up or downloads one.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::config::{ENGINE_MAX_TIMEOUT, ENGINE_MIN_TIMEOUT, EngineConfig};
use crate::models::Choice;
use crate::process::{self, RunEnd};

#[derive(Debug, thiserror::Error)]
pub(crate) enum EngineError {
    #[error("the engine failed: {0}")]
    Failed(String),
    #[error("the engine's result could not be read")]
    BadResult,
    #[error("cancelled")]
    Cancelled,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Transcript {
    pub(crate) text: String,
    /// The language the engine reports, when it does.
    pub(crate) lang: Option<String>,
}

pub(crate) fn arguments(
    config: &EngineConfig,
    choice: &Choice,
    model: &Path,
    wav: &Path,
    out_base: &Path,
) -> Vec<String> {
    let text = |path: &Path| path.to_string_lossy().into_owned();
    vec![
        "--backend".to_string(),
        choice.backend.to_string(),
        "-m".to_string(),
        text(model),
        "-f".to_string(),
        text(wav),
        "-l".to_string(),
        choice.language.clone(),
        "-t".to_string(),
        config.threads.to_string(),
        "--vad".to_string(),
        "-vm".to_string(),
        text(&config.models_dir.join(&config.vad_model)),
        "-pp".to_string(),
        "-ojf".to_string(),
        "-of".to_string(),
        text(out_base),
    ]
}

/// The plain text of CrispASR's full JSON: the `text` of every segment, in order.
pub(crate) fn parse(json: &Value) -> Option<Transcript> {
    let segments = json.get("transcription")?.as_array()?;
    let mut parts = Vec::with_capacity(segments.len());
    for segment in segments {
        if let Some(text) = segment.get("text").and_then(Value::as_str) {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !text.is_empty() {
                parts.push(text);
            }
        }
    }
    let lang = json
        .get("result")
        .and_then(|result| result.get("language"))
        .and_then(Value::as_str)
        .map(|lang| lang.trim().to_ascii_lowercase())
        .filter(|lang| !lang.is_empty());
    Some(Transcript {
        text: parts.join(" ").replace('\0', ""),
        lang,
    })
}

fn timeout_for(duration_secs: Option<f64>) -> Duration {
    let wanted = duration_secs
        .filter(|seconds| seconds.is_finite())
        .map_or(ENGINE_MIN_TIMEOUT, |seconds| {
            Duration::from_secs_f64((seconds * 2.0 + 300.0).clamp(0.0, 1.0e6))
        });
    wanted.clamp(ENGINE_MIN_TIMEOUT, ENGINE_MAX_TIMEOUT)
}

/// Recognises `wav`. The engine child is killed when `cancel` fires.
pub(crate) async fn transcribe(
    config: &EngineConfig,
    choice: &Choice,
    wav: &Path,
    work: &Path,
    duration_secs: Option<f64>,
    cancel: &CancellationToken,
) -> Result<Transcript, EngineError> {
    let model = choice.path(config);
    let out_base = work.join("result");
    let args = arguments(config, choice, &model, wav, &out_base);
    match process::run(&config.crispasr, &args, timeout_for(duration_secs), cancel).await {
        Ok(RunEnd::Success) => {}
        Ok(RunEnd::Cancelled) => return Err(EngineError::Cancelled),
        Ok(RunEnd::TimedOut) => return Err(EngineError::Failed("it timed out".to_string())),
        Ok(RunEnd::Failed(reason)) => return Err(EngineError::Failed(reason)),
        Err(error) => return Err(EngineError::Failed(format!("it could not start: {error}"))),
    }
    let bytes = tokio::fs::read(out_base.with_extension("json"))
        .await
        .map_err(|_| EngineError::BadResult)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| EngineError::BadResult)?;
    parse(&value).ok_or(EngineError::BadResult)
}

#[cfg(test)]
mod tests;
