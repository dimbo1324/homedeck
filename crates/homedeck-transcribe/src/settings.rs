use std::path::PathBuf;

use homedeck_core::AppPaths;

use crate::layout::write_atomically;
use crate::model::TranscribeSettings;
use crate::{Result, TranscribeError};

const FILE_NAME: &str = "transcribe.json";

pub fn settings_file(paths: &AppPaths) -> PathBuf {
    paths.settings_dir().join(FILE_NAME)
}

/// The saved settings; a missing or damaged file gives the defaults and is left as it is
/// until an explicit [`save`] replaces it.
pub fn load(paths: &AppPaths) -> TranscribeSettings {
    std::fs::read_to_string(settings_file(paths))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(paths: &AppPaths, settings: &TranscribeSettings) -> Result<()> {
    let text = serde_json::to_string_pretty(settings).map_err(|error| TranscribeError::Io {
        context: "cannot serialise the transcription settings".to_string(),
        source: std::io::Error::other(error),
    })?;
    write_atomically(&settings_file(paths), text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Device, SpeakerMode};

    #[test]
    fn missing_settings_are_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::for_root(dir.path());
        assert_eq!(load(&paths), TranscribeSettings::default());
    }

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::for_root(dir.path());
        let mut settings = TranscribeSettings {
            language: "en".to_string(),
            device: Device::Cpu,
            speakers: SpeakerMode::Off,
            parallel: 3,
            ..TranscribeSettings::default()
        };
        settings
            .model_preferences
            .insert("en".to_string(), "cohere".to_string());
        save(&paths, &settings).unwrap();
        assert_eq!(load(&paths), settings);
    }

    #[test]
    fn a_damaged_file_gives_defaults_and_is_not_overwritten_by_load() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::for_root(dir.path());
        let file = settings_file(&paths);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{ broken").unwrap();
        assert_eq!(load(&paths), TranscribeSettings::default());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ broken");
        save(&paths, &TranscribeSettings::default()).unwrap();
        assert!(
            serde_json::from_str::<TranscribeSettings>(&std::fs::read_to_string(&file).unwrap())
                .is_ok()
        );
    }
}
