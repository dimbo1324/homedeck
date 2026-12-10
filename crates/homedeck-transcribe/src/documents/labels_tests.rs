use super::labels::Labels;
use crate::model::DocumentLanguage;

const RU: Labels = Labels(DocumentLanguage::Ru);
const EN: Labels = Labels(DocumentLanguage::En);

#[test]
fn the_title_carries_the_file_name_after_the_kind() {
    assert_eq!(EN.title("talk.mp3"), "Transcript: talk.mp3");
    assert_eq!(RU.title("встреча.mp4"), "Транскрипт: встреча.mp4");
    assert_eq!(EN.title(""), "Transcript: ");
}

#[test]
fn every_fixed_label_differs_between_the_languages() {
    let pairs = [
        (EN.file(), RU.file()),
        (EN.duration(), RU.duration()),
        (EN.language(), RU.language()),
        (EN.model(), RU.model()),
        (EN.speakers(), RU.speakers()),
        (EN.made(), RU.made()),
        (EN.no_speakers(), RU.no_speakers()),
        (EN.note(), RU.note()),
        (EN.pdf_kind(), RU.pdf_kind()),
        (EN.pdf_speakers(), RU.pdf_speakers()),
    ];
    for (english, russian) in pairs {
        assert!(!english.is_empty() && !russian.is_empty());
        assert_ne!(english, russian);
        assert!(english.is_ascii(), "{english}");
        assert!(!russian.is_ascii(), "{russian}");
    }
}

#[test]
fn the_russian_labels_are_the_standalone_tools_words() {
    assert_eq!(RU.file(), "Файл");
    assert_eq!(RU.duration(), "Длительность");
    assert_eq!(RU.language(), "Язык");
    assert_eq!(RU.model(), "Модель");
    assert_eq!(RU.speakers(), "Говорящие");
    assert_eq!(RU.made(), "Распознано");
    assert_eq!(RU.no_speakers(), "не разделялись");
    assert_eq!(RU.speaker(3), "Спикер 3");
}

#[test]
fn speakers_are_numbered_in_the_document_language() {
    assert_eq!(EN.speaker(1), "Speaker 1");
    assert_eq!(EN.speaker(12), "Speaker 12");
    assert_eq!(RU.speaker(1), "Спикер 1");
}

#[test]
fn a_speaker_and_a_time_are_joined_with_a_dash() {
    assert_eq!(
        EN.speaker_time("Speaker 1", "00:01:02"),
        "Speaker 1 — 00:01:02"
    );
    assert_eq!(
        RU.speaker_time("Спикер 2", "00:00:09"),
        "Спикер 2 — 00:00:09"
    );
}

#[test]
fn the_made_line_always_says_utc_and_names_the_elapsed_time_when_known() {
    assert_eq!(
        EN.made_value("2026-12-10T00:30:00Z", Some("00:05:00")),
        "2026-12-10T00:30:00Z (UTC), in 00:05:00"
    );
    assert_eq!(
        RU.made_value("2026-12-10T00:30:00Z", Some("00:05:00")),
        "2026-12-10T00:30:00Z (UTC), за 00:05:00"
    );
    assert_eq!(
        EN.made_value("2026-12-10T00:30:00Z", None),
        "2026-12-10T00:30:00Z (UTC)"
    );
    assert_eq!(
        RU.made_value("2026-12-10T00:30:00Z", None),
        "2026-12-10T00:30:00Z (UTC)"
    );
}

#[test]
fn a_pdf_share_is_the_time_and_the_percent() {
    assert_eq!(EN.pdf_share("00:00:30", 25), "00:00:30 · 25%");
    assert_eq!(RU.pdf_share("00:00:00", 0), "00:00:00 · 0%");
}

#[test]
fn the_note_explains_that_speakers_have_no_names() {
    assert!(EN.note().contains("does not know names"));
    assert!(RU.note().contains("имён она не знает"));
}
