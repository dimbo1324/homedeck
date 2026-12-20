//! The language of a message (spec F-IDX-5), for its full-text configuration and for the
//! transcriber's model choice. Three languages are told apart; anything else, and any text
//! too short to judge, is `other` and indexed with the `simple` configuration.

use std::sync::OnceLock;

use lingua::{Language, LanguageDetector, LanguageDetectorBuilder};

const MIN_CHARS: usize = 12;
/// Below this confidence the text is mixed or ambiguous; `other` is the honest answer.
const MIN_CONFIDENCE: f64 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Ru,
    Es,
    En,
    Other,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::Es => "es",
            Self::En => "en",
            Self::Other => "other",
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code {
            "ru" => Self::Ru,
            "es" => Self::Es,
            "en" => Self::En,
            _ => Self::Other,
        }
    }

    /// The Postgres text search configuration (migration 0001).
    pub fn ts_config(self) -> &'static str {
        match self {
            Self::Ru => "hd_russian",
            Self::Es => "hd_spanish",
            Self::En => "hd_english",
            Self::Other => "hd_simple",
        }
    }
}

fn detector() -> &'static LanguageDetector {
    static DETECTOR: OnceLock<LanguageDetector> = OnceLock::new();
    DETECTOR.get_or_init(|| {
        LanguageDetectorBuilder::from_languages(&[
            Language::Russian,
            Language::Spanish,
            Language::English,
        ])
        .with_low_accuracy_mode()
        .build()
    })
}

pub fn detect(text: &str) -> Lang {
    let letters: String = text
        .split_whitespace()
        .filter(|word| !crate::urls::looks_like_url(word))
        .collect::<Vec<_>>()
        .join(" ");
    if letters.chars().filter(|c| c.is_alphabetic()).count() < MIN_CHARS {
        return Lang::Other;
    }
    let confidences = detector().compute_language_confidence_values(&letters);
    match confidences.first() {
        Some((language, confidence)) if *confidence >= MIN_CONFIDENCE => match language {
            Language::Russian => Lang::Ru,
            Language::Spanish => Lang::Es,
            Language::English => Lang::En,
        },
        _ => Lang::Other,
    }
}

#[cfg(test)]
mod tests;
