use serde_json::{Value, json};

use super::labels::Labels;
use super::page::{PALETTE, colour, html};
use super::transcript::{RunInfo, Transcript};
use crate::model::DocumentLanguage;

const RU: Labels = Labels(DocumentLanguage::Ru);
const EN: Labels = Labels(DocumentLanguage::En);

fn info(name: &str) -> RunInfo {
    RunInfo {
        file_name: name.to_string(),
        duration_s: 9132.4,
        language: "en".to_string(),
        model_title: "Cohere Transcribe 2 q8_0".to_string(),
        finished_utc: "2026-12-10T00:30:00Z".to_string(),
        elapsed_s: None,
    }
}

fn item(start: i64, text: &str, speaker: Option<u32>) -> Value {
    let mut data = json!({"offsets": {"from": start, "to": start + 2000}, "text": text});
    if let Some(speaker) = speaker {
        data["speaker"] = json!(format!("(speaker {speaker}) "));
    }
    data
}

fn page(items: Vec<Value>, name: &str, labels: Labels) -> String {
    let transcript = Transcript::from_crispasr(&json!({ "transcription": items }));
    html(&transcript, &info(name), labels)
}

#[test]
fn title_header_and_footer() {
    let page = page(
        vec![item(0, "Why so serious?", Some(0))],
        "Темный_рыцарь.mp4",
        RU,
    );
    assert!(page.contains("<h1>Темный рыцарь</h1>"));
    assert!(page.contains("2026-12-10T00:30:00Z (UTC)"));
    assert!(page.contains("content: \"Транскрипт: Темный_рыцарь.mp4\""));
    assert!(page.contains("02:32:12"));
    assert!(page.contains("<html lang=\"en\">"));
}

#[test]
fn the_english_page_uses_english_labels() {
    let page = page(vec![item(0, "a", Some(0))], "talk.mp3", EN);
    assert!(page.contains("<div class=\"kind\">Transcript</div>"));
    assert!(page.contains("<dt>Duration</dt>"));
    assert!(page.contains("<dt>Transcribed</dt>"));
    assert!(page.contains("Speaker 1"));
    assert!(page.contains("00:00:02 · 100%"));
    assert!(page.contains("content: \"Transcript: talk.mp3\""));
}

#[test]
fn text_is_escaped() {
    let page = page(
        vec![item(0, "<script>alert(\"x\")</script> & 'co'", Some(0))],
        "a.mp3",
        EN,
    );
    assert!(!page.contains("<script>"));
    assert!(
        page.contains("&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt; &amp; &#x27;co&#x27;")
    );
}

#[test]
fn a_hostile_file_name_cannot_leave_the_style_element_or_the_title() {
    let page = page(
        vec![item(0, "a", None)],
        "x</style><script>alert(1)</script>\".mp4",
        EN,
    );
    assert!(!page.contains("</style><script>"));
    assert!(!page.contains("<script>"));
    assert_eq!(page.matches("</style>").count(), 1);
}

#[test]
fn one_block_per_turn_and_a_colour_per_speaker() {
    let page = page(
        vec![
            item(0, "a", Some(0)),
            item(3000, "b", Some(0)),
            item(6000, "c", Some(1)),
        ],
        "a.mp3",
        RU,
    );
    assert_eq!(page.matches("<section class=\"turn\">").count(), 2);
    assert!(page.contains(&format!("color:{}", PALETTE[0])));
    assert!(page.contains(&format!("color:{}", PALETTE[1])));
    assert!(page.contains("<span class=\"time\">00:00:03</span>b"));
    assert!(page.contains("Спикер 2"));
}

#[test]
fn the_palette_wraps_after_sixteen_speakers() {
    assert_eq!(colour(Some(16)), PALETTE[0]);
    assert_eq!(colour(Some(17)), PALETTE[1]);
    assert_eq!(colour(None), "#9ca3af");
}

#[test]
fn no_legend_without_speakers_and_no_name_in_the_turn() {
    let page = page(vec![item(0, "plain", None)], "a.mp3", EN);
    assert!(!page.contains("class=\"legend\""));
    assert!(page.contains("<span class=\"name\" style=\"color:#9ca3af\"></span>"));
}

#[test]
fn nothing_is_fetched() {
    let page = page(vec![item(0, "plain", Some(0))], "a.mp3", EN);
    for needle in [
        "http://", "https://", "url(", "<link", "<img", "<script", "@import",
    ] {
        assert!(!page.contains(needle), "{needle}");
    }
}

#[test]
fn the_legend_orders_by_speaking_time_and_scales_the_bars() {
    let page = page(
        vec![
            json!({"offsets": {"from": 0, "to": 1000}, "text": "a", "speaker": "(speaker 0) "}),
            json!({"offsets": {"from": 1000, "to": 4000}, "text": "b", "speaker": "(speaker 1) "}),
        ],
        "a.mp3",
        EN,
    );
    let second = page.find("Speaker 2").unwrap();
    let first = page.find("Speaker 1").unwrap();
    assert!(second < first);
    assert!(page.contains("width:100.0%"));
    assert!(page.contains("width:33.3%"));
    assert!(page.contains("00:00:03 · 75%"));
}

#[test]
fn the_model_title_and_the_language_are_escaped_too() {
    let transcript = Transcript::from_crispasr(&json!({ "transcription": [item(0, "a", None)] }));
    let mut run = info("a.mp3");
    run.model_title = "<b>Model</b> & \"co\"".to_string();
    run.language = "en\"><script>x</script>".to_string();
    let page = html(&transcript, &run, EN);
    assert!(!page.contains("<b>Model"));
    assert!(!page.contains("<script>"));
    assert!(page.contains("&lt;b&gt;Model&lt;/b&gt; &amp; &quot;co&quot;"));
    assert!(page.contains("<html lang=\"en&quot;&gt;&lt;script&gt;x&lt;/script&gt;\">"));
}

#[test]
fn a_speaker_label_with_markup_shows_only_its_number() {
    let page = page(
        vec![json!({
            "offsets": {"from": 0, "to": 1000},
            "text": "hi",
            "speaker": "(speaker 3)<img src=x onerror=alert(1)>"
        })],
        "a.mp3",
        EN,
    );
    assert!(!page.contains("<img"));
    assert!(page.contains("Speaker 4"));
}

#[test]
fn an_ampersand_is_escaped_once() {
    let page = page(vec![item(0, "fish &amp; chips", None)], "a.mp3", EN);
    assert!(page.contains("fish &amp;amp; chips"));
}

#[test]
fn a_file_name_with_a_backslash_or_a_line_break_stays_inside_the_css_string() {
    let page = page(
        vec![item(0, "a", None)],
        "a\\\"; } body{display:none}\n.mp4",
        EN,
    );
    assert!(page.contains("a\\\\\\\"; } body{display:none} .mp4"));
    assert_eq!(page.matches("</style>").count(), 1);
}

#[test]
fn an_empty_transcript_still_prints_a_page_with_its_header() {
    let page = page(Vec::new(), "silence.wav", EN);
    assert!(page.starts_with("<!doctype html>"));
    assert!(page.ends_with("</body></html>"));
    assert!(page.contains("<h1>silence</h1>"));
    assert!(page.contains("<main></main>"));
    assert!(!page.contains("class=\"legend\""));
}

#[test]
fn many_alternating_speakers_give_a_turn_each_and_every_one_a_colour() {
    let items: Vec<Value> = (0..40)
        .map(|index| item(index * 1000, "x", Some((index % 20) as u32)))
        .collect();
    let page = page(items, "a.mp3", EN);
    assert_eq!(page.matches("<section class=\"turn\">").count(), 40);
    assert_eq!(page.matches("<li>").count(), 20);
    for colour in PALETTE {
        assert!(page.contains(colour));
    }
}

#[test]
fn a_cyrillic_name_with_spaces_and_dots_titles_the_page() {
    let page = page(vec![item(0, "a", None)], "Мой разговор_2026.12.10.m4a", RU);
    assert!(page.contains("<h1>Мой разговор 2026.12.10</h1>"));
}
