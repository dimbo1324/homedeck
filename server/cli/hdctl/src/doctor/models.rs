//! The speech model files of the transcriber, in the models folder of the data folder.

use super::finding::{Finding, Group};
use crate::layout::Layout;

pub(crate) const DEFAULT_GENERAL: &str = "ggml-large-v3-turbo-q5_0.bin";
pub(crate) const DEFAULT_RUSSIAN: &str = "gigaam-multilingual-v2-e2e-rnnt-q8_0.gguf";
pub(crate) const DEFAULT_VAD: &str = "ggml-silero-v6.2.0.bin";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FileState {
    Missing,
    Empty,
    Present,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ModelsFact {
    NotChecked(String),
    NotNeeded,
    Folder {
        dir: String,
        files: Vec<(String, FileState)>,
    },
}

pub(crate) fn gather(layout: &Layout, media_on: bool) -> ModelsFact {
    if !media_on {
        return ModelsFact::NotNeeded;
    }
    let Some(paths) = &layout.paths else {
        return ModelsFact::NotChecked(
            "the data folder is not known (HOMEDECK_DATA is not in .env)".to_string(),
        );
    };
    if !paths.models.is_dir() {
        return ModelsFact::NotChecked(format!(
            "{} is not visible from here; run hdctl doctor on the host",
            paths.models.display()
        ));
    }
    let name = |key: &str, default: &str| {
        layout
            .value(key)
            .map_or_else(|| default.to_string(), str::to_string)
    };
    let files = [
        name("TRANSCRIBER_MODEL_GENERAL", DEFAULT_GENERAL),
        name("TRANSCRIBER_MODEL_RU", DEFAULT_RUSSIAN),
        name("TRANSCRIBER_VAD_MODEL", DEFAULT_VAD),
    ]
    .into_iter()
    .map(|file| {
        let state = match std::fs::metadata(paths.models.join(&file)) {
            Ok(meta) if meta.is_file() && meta.len() > 0 => FileState::Present,
            Ok(meta) if meta.is_file() => FileState::Empty,
            _ => FileState::Missing,
        };
        (file, state)
    })
    .collect();
    ModelsFact::Folder {
        dir: paths.models.display().to_string(),
        files,
    }
}

pub(crate) fn judge(fact: &ModelsFact, ai_on: bool) -> Vec<Finding> {
    let group = Group::Models;
    let mut findings = match fact {
        ModelsFact::NotChecked(reason) => vec![Finding::not_checked(
            "models.speech",
            group,
            "Speech models",
            reason.clone(),
        )],
        ModelsFact::NotNeeded => vec![Finding::ok(
            "models.speech",
            group,
            "Speech models",
            "the media profile is off, so none are needed",
        )],
        ModelsFact::Folder { dir, files } => judge_folder(dir, files),
    };
    if ai_on {
        findings.push(Finding::not_checked(
            "models.embedding",
            group,
            "Search model (BAAI/bge-m3)",
            "it lives in a Docker volume, not a folder; the enricher's /readyz says whether it loaded",
        ));
    }
    findings
}

fn judge_folder(dir: &str, files: &[(String, FileState)]) -> Vec<Finding> {
    let group = Group::Models;
    let mut findings = Vec::new();
    for (file, state) in files {
        match state {
            FileState::Present => {}
            FileState::Missing => findings.push(Finding::problem(
                "models.speech",
                group,
                format!("Speech model {file}"),
                format!("is not in {dir}"),
                "download it from Hugging Face into that folder (setup.ps1 prints where each one comes from)",
            )),
            FileState::Empty => findings.push(Finding::problem(
                "models.speech",
                group,
                format!("Speech model {file}"),
                "is an empty file, a download that stopped",
                "delete it and download it again",
            )),
        }
    }
    if findings.is_empty() {
        findings.push(Finding::ok(
            "models.speech",
            group,
            "Speech models",
            format!("{} files in {dir}", files.len()),
        ));
    }
    findings
}

#[cfg(test)]
mod tests;
