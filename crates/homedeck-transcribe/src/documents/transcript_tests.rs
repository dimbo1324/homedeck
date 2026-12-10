use serde_json::{Value, json};

use super::labels::Labels;
use super::transcript::{RunInfo, Transcript, clock};
use crate::model::DocumentLanguage;

const EN: Labels = Labels(DocumentLanguage::En);
const RU: Labels = Labels(DocumentLanguage::Ru);

fn info() -> RunInfo {
    RunInfo {
        file_name: "a.mp3".to_string(),
        duration_s: 10.0,
        language: "ru".to_string(),
        model_title: "M".to_string(),
        finished_utc: "2026-12-10T00:00:00Z".to_string(),
        elapsed_s: None,
    }
}

fn parse(items: Vec<Value>) -> Transcript {
    Transcript::from_crispasr(&json!({ "transcription": items }))
}

fn speaker_of(label: Value) -> Option<u32> {
    let parsed = parse(vec![json!({
        "offsets": {"from": 0, "to": 1000},
        "text": "x",
        "speaker": label
    })]);
    parsed.segments[0].speaker
}

#[test]
fn speaker_labels_are_read_from_the_engines_wording_only() {
    assert_eq!(speaker_of(json!("(speaker 0) ")), Some(0));
    assert_eq!(speaker_of(json!("(speaker 12)")), Some(12));
    assert_eq!(speaker_of(json!("speaker   7")), Some(7));
    assert_eq!(speaker_of(json!("(speaker x)")), None);
    assert_eq!(speaker_of(json!("")), None);
    assert_eq!(speaker_of(json!("narrator")), None);
    assert_eq!(speaker_of(json!(3)), None);
    assert_eq!(speaker_of(json!(["speaker 1"])), None);
    assert_eq!(speaker_of(json!(null)), None);
}

#[test]
fn a_speaker_number_too_large_to_show_is_no_speaker_and_never_overflows() {
    assert_eq!(speaker_of(json!("(speaker 99999999999999)")), None);
    let parsed = parse(vec![json!({
        "offsets": {"from": 0, "to": 1000},
        "text": "x",
        "speaker": "(speaker 4294967295)"
    })]);
    for labels in [EN, RU] {
        assert!(!parsed.markdown(&info(), labels).is_empty());
        assert!(!parsed.plain_text(&info(), labels).is_empty());
        assert!(!super::page::html(&parsed, &info(), labels).is_empty());
    }
}

#[test]
fn text_is_collapsed_to_single_spaces_and_must_be_a_string() {
    let parsed = parse(vec![
        json!({"offsets": {"from": 0, "to": 1}, "text": "a\t b\n\nc\u{a0}d  "}),
        json!({"offsets": {"from": 1, "to": 2}, "text": 42}),
        json!({"offsets": {"from": 2, "to": 3}, "text": null}),
        json!({"offsets": {"from": 3, "to": 4}, "text": ["x"]}),
        json!({"offsets": {"from": 4, "to": 5}}),
        json!("not an object"),
        json!(null),
    ]);
    assert_eq!(parsed.segments.len(), 1);
    assert_eq!(parsed.segments[0].text, "a b c d");
}

#[test]
fn segments_with_equal_starts_keep_the_engines_order() {
    let parsed = parse(
        ["first", "second", "third"]
            .iter()
            .map(|text| json!({"offsets": {"from": 500, "to": 900}, "text": text}))
            .collect(),
    );
    let texts: Vec<_> = parsed
        .segments
        .iter()
        .map(|segment| segment.text.as_str())
        .collect();
    assert_eq!(texts, ["first", "second", "third"]);
}

#[test]
fn clock_stamps_are_read_with_any_hour_width_and_fraction_width() {
    let stamp = |from: &str| {
        parse(vec![json!({"timestamps": {"from": from}, "text": "x"})]).segments[0].start_ms
    };
    assert_eq!(stamp("00:00:01.500"), 1500);
    assert_eq!(stamp("00:00:01,5"), 1500);
    assert_eq!(stamp("1:02:03.4"), 3_723_400);
    assert_eq!(stamp("100:00:00.000"), 360_000_000);
    assert_eq!(stamp(" 00:00:02.000 "), 2000);
    assert_eq!(stamp("00:00:01"), 0);
    assert_eq!(stamp("soon"), 0);
    assert_eq!(stamp(""), 0);
}

#[test]
fn offsets_win_over_timestamps_and_odd_numbers_do_not_panic() {
    let parsed = parse(vec![
        json!({"offsets": {"from": 7000}, "timestamps": {"from": "00:00:01.000"}, "text": "a"}),
        json!({"offsets": {"from": -5, "to": -1}, "text": "b"}),
        json!({"offsets": {"from": "oops"}, "timestamps": {"from": "00:00:03.000"}, "text": "c"}),
        json!({"offsets": {"from": 9.9e18, "to": 1.0e30}, "text": "d"}),
    ]);
    let starts: Vec<_> = parsed
        .segments
        .iter()
        .map(|segment| (segment.start_ms, segment.text.as_str()))
        .collect();
    assert_eq!(starts[0], (-5, "b"));
    assert_eq!(starts[1], (3000, "c"));
    assert_eq!(starts[2], (7000, "a"));
    assert_eq!(starts[3].1, "d");
    assert!(!parsed.markdown(&info(), EN).is_empty());
    assert!(!parsed.plain_text(&info(), EN).is_empty());
}

#[test]
fn a_segment_that_ends_before_it_starts_adds_no_speaking_time() {
    let parsed = parse(vec![
        json!({"offsets": {"from": 5000, "to": 1000}, "text": "x", "speaker": "(speaker 0)"}),
        json!({"offsets": {"from": 6000, "to": 7500}, "text": "y", "speaker": "(speaker 0)"}),
    ]);
    assert_eq!(parsed.speaking_time().get(&0), Some(&1.5));
}

#[test]
fn one_labelled_segment_among_unlabelled_ones_means_speakers_exist() {
    let parsed = parse(vec![
        json!({"offsets": {"from": 0, "to": 1000}, "text": "a"}),
        json!({"offsets": {"from": 1000, "to": 2000}, "text": "b", "speaker": "(speaker 1)"}),
    ]);
    assert!(parsed.has_speakers());
    assert_eq!(parsed.speaking_time().len(), 1);
    assert!(
        parsed
            .markdown(&info(), EN)
            .contains("- Speakers: Speaker 2 — 00:00:01")
    );
}

#[test]
fn an_empty_transcript_still_writes_every_document_with_its_header() {
    let parsed = parse(Vec::new());
    let markdown = parsed.markdown(&info(), EN);
    assert!(markdown.starts_with("# Transcript: a.mp3\n"));
    assert!(markdown.contains("- Speakers: not separated"));
    assert!(markdown.ends_with("---\n"));
    let text = parsed.plain_text(&info(), RU);
    assert!(text.starts_with("Транскрипт: a.mp3\n"));
    assert!(text.ends_with("\n\n"));
    assert_eq!(parsed.timed_lines(), "");
}

#[test]
fn the_documents_keep_cyrillic_and_markup_characters_as_they_are() {
    let parsed = parse(vec![
        json!({"offsets": {"from": 0, "to": 1000}, "text": "Привет <b>мир</b> & \"друзья\""}),
    ]);
    assert!(
        parsed
            .markdown(&info(), RU)
            .contains("Привет <b>мир</b> & \"друзья\"")
    );
    assert!(
        parsed
            .plain_text(&info(), RU)
            .contains("[00:00:00] Привет <b>мир</b> & \"друзья\"")
    );
}

#[test]
fn a_file_name_with_backticks_does_not_break_the_title_line() {
    let mut named = info();
    named.file_name = "a`b`.mp3".to_string();
    let markdown = parse(vec![json!({"offsets": {"from": 0}, "text": "x"})]).markdown(&named, EN);
    assert!(markdown.starts_with("# Transcript: a`b`.mp3\n"));
}

#[test]
fn the_clock_truncates_and_never_panics() {
    assert_eq!(clock(59.999), "00:00:59");
    assert_eq!(clock(3599.9), "00:59:59");
    assert_eq!(clock(0.4), "00:00:00");
    assert_eq!(clock(f64::INFINITY), "00:00:00");
    assert_eq!(clock(f64::NEG_INFINITY), "00:00:00");
    assert!(!clock(1e300).is_empty());
}

#[test]
fn a_very_long_recording_is_rendered_in_order() {
    let items: Vec<Value> = (0..20_000)
        .rev()
        .map(|index| {
            json!({
                "offsets": {"from": index * 1000, "to": index * 1000 + 900},
                "text": format!("line {index}"),
                "speaker": format!("(speaker {})", index % 3)
            })
        })
        .collect();
    let parsed = parse(items);
    assert_eq!(parsed.segments.len(), 20_000);
    assert!(
        parsed
            .segments
            .windows(2)
            .all(|pair| pair[0].start_ms <= pair[1].start_ms)
    );
    assert_eq!(parsed.speaking_time().len(), 3);
    let page = super::page::html(&parsed, &info(), EN);
    assert_eq!(page.matches("<section class=\"turn\">").count(), 20_000);
}
