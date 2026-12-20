//! Which model hears which language (spec F-TR-2): GigaAM-Multilingual for Russian, Whisper
//! for Spanish, English and anything else, with Whisper's own detection when the language
//! is not known.

use std::path::PathBuf;

use crate::config::EngineConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Choice {
    /// CrispASR's `--backend`, as the homedeck catalog names it.
    pub(crate) backend: &'static str,
    pub(crate) file: String,
    /// `-l`: an ISO 639-1 code, or `auto`.
    pub(crate) language: String,
}

impl Choice {
    /// The name stored with a transcript.
    pub(crate) fn model_name(&self) -> String {
        std::path::Path::new(&self.file).file_stem().map_or_else(
            || self.file.clone(),
            |stem| stem.to_string_lossy().into_owned(),
        )
    }

    pub(crate) fn path(&self, config: &EngineConfig) -> PathBuf {
        config.models_dir.join(&self.file)
    }
}

fn code_of(hint: Option<&str>) -> Option<String> {
    let hint = hint?.trim().to_ascii_lowercase();
    let mut parts = hint.split(['-', '_']);
    let code = parts.next().unwrap_or_default();
    let region = parts.next();
    let well_formed = code.len() == 2
        && code.bytes().all(|b| b.is_ascii_lowercase())
        && region.is_none_or(|region| {
            (region.len() == 2 && region.bytes().all(|b| b.is_ascii_lowercase()))
                || (region.len() == 3 && region.bytes().all(|b| b.is_ascii_digit()))
        })
        && parts.next().is_none();
    well_formed.then(|| code.to_string())
}

pub(crate) fn choose(hint: Option<&str>, config: &EngineConfig) -> Choice {
    match code_of(hint) {
        Some(code) if code == "ru" => Choice {
            backend: "gigaam-mlv2",
            file: config.russian_model.clone(),
            language: code,
        },
        Some(code) => Choice {
            backend: "whisper",
            file: config.general_model.clone(),
            language: code,
        },
        None => Choice {
            backend: "whisper",
            file: config.general_model.clone(),
            language: "auto".to_string(),
        },
    }
}

#[cfg(test)]
pub(crate) mod tests;
