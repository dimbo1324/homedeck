use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::labels::Labels;

// A constant pattern, exercised by the tests below, so compiling it cannot fail.
static SPEAKER_LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"speaker\s+(\d+)").expect("a fixed, valid pattern"));
static CLOCK_STAMP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\d+):(\d{2}):(\d{2})[.,](\d{1,3})$").expect("a fixed, valid pattern")
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Segment {
    pub(crate) start_ms: i64,
    pub(crate) end_ms: i64,
    pub(crate) speaker: Option<u32>,
    pub(crate) text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RunInfo {
    pub(crate) file_name: String,
    pub(crate) duration_s: f64,
    pub(crate) language: String,
    pub(crate) model_title: String,
    pub(crate) finished_utc: String,
    pub(crate) elapsed_s: Option<f64>,
}

/// `hh:mm:ss`, the hours growing past 99 rather than wrapping.
pub(crate) fn clock(seconds: f64) -> String {
    let whole = if seconds.is_finite() && seconds > 0.0 {
        seconds as u64
    } else {
        0
    };
    format!(
        "{:02}:{:02}:{:02}",
        whole / 3600,
        whole % 3600 / 60,
        whole % 60
    )
}

/// Segments in time order; speaker numbers are shown to people starting from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Transcript {
    pub(crate) segments: Vec<Segment>,
}

impl Transcript {
    /// Reads a CrispASR `-ojf` result defensively: a segment without text is dropped, one
    /// without offsets falls back on its timestamps and then on zero.
    pub(crate) fn from_crispasr(data: &Value) -> Self {
        let mut segments: Vec<Segment> = data
            .get("transcription")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let text = item
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                if text.is_empty() {
                    return None;
                }
                let speaker = item
                    .get("speaker")
                    .and_then(Value::as_str)
                    .and_then(|label| SPEAKER_LABEL.captures(label))
                    .and_then(|captures| captures[1].parse::<u32>().ok())
                    .filter(|speaker| *speaker < u32::MAX);
                Some(Segment {
                    start_ms: moment(item, "from"),
                    end_ms: moment(item, "to"),
                    speaker,
                    text,
                })
            })
            .collect();
        segments.sort_by_key(|segment| segment.start_ms);
        Self { segments }
    }

    pub(crate) fn has_speakers(&self) -> bool {
        self.segments
            .iter()
            .any(|segment| segment.speaker.is_some())
    }

    /// Seconds each speaker talks, by speaker number.
    pub(crate) fn speaking_time(&self) -> BTreeMap<u32, f64> {
        let mut totals = BTreeMap::new();
        for segment in &self.segments {
            if let Some(speaker) = segment.speaker {
                let spoken = ((segment.end_ms - segment.start_ms) as f64 / 1000.0).max(0.0);
                *totals.entry(speaker).or_insert(0.0) += spoken;
            }
        }
        totals
    }

    pub(crate) fn markdown(&self, info: &RunInfo, labels: Labels) -> String {
        let speakers = if self.has_speakers() {
            self.speaking_time()
                .into_iter()
                .map(|(speaker, seconds)| {
                    labels.speaker_time(&labels.speaker(speaker + 1), &clock(seconds))
                })
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            labels.no_speakers().to_string()
        };
        let elapsed = info.elapsed_s.map(clock);
        let made = labels.made_value(&info.finished_utc, elapsed.as_deref());
        let mut lines = vec![
            format!("# {}", labels.title(&info.file_name)),
            String::new(),
            format!("- {}: `{}`", labels.file(), info.file_name),
            format!("- {}: {}", labels.duration(), clock(info.duration_s)),
            format!("- {}: {}", labels.language(), info.language),
            format!("- {}: {}", labels.model(), info.model_title),
            format!("- {}: {speakers}", labels.speakers()),
            format!("- {}: {made}", labels.made()),
            String::new(),
            format!("> {}", labels.note()),
            String::new(),
            "---".to_string(),
        ];

        let mut previous: Option<u32> = None;
        for (index, segment) in self.segments.iter().enumerate() {
            let stamp = clock(segment.start_ms as f64 / 1000.0);
            match segment.speaker {
                Some(speaker) if index == 0 || Some(speaker) != previous => {
                    lines.push(String::new());
                    lines.push(format!("**{}** · `{stamp}`", labels.speaker(speaker + 1)));
                    lines.push(String::new());
                    lines.push(segment.text.clone());
                }
                _ => {
                    lines.push(String::new());
                    lines.push(format!("`{stamp}` {}", segment.text));
                }
            }
            previous = segment.speaker;
        }
        lines.join("\n") + "\n"
    }

    pub(crate) fn plain_text(&self, info: &RunInfo, labels: Labels) -> String {
        let mut lines = vec![
            labels.title(&info.file_name),
            format!(
                "{}: {}; {}: {}; {}: {} (UTC)",
                labels.language(),
                info.language,
                labels.model(),
                info.model_title,
                labels.made(),
                info.finished_utc
            ),
            String::new(),
        ];
        for segment in &self.segments {
            let stamp = clock(segment.start_ms as f64 / 1000.0);
            lines.push(match segment.speaker {
                None => format!("[{stamp}] {}", segment.text),
                Some(speaker) => {
                    format!(
                        "[{stamp}] {}: {}",
                        labels.speaker(speaker + 1),
                        segment.text
                    )
                }
            });
        }
        lines.join("\n") + "\n"
    }

    /// `[hh:mm:ss] text`, a line per segment: what a comparison shows.
    pub(crate) fn timed_lines(&self) -> String {
        self.segments
            .iter()
            .map(|segment| {
                format!(
                    "[{}] {}",
                    clock(segment.start_ms as f64 / 1000.0),
                    segment.text
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn moment(item: &Value, edge: &str) -> i64 {
    let from_offsets = item
        .get("offsets")
        .and_then(|offsets| offsets.get(edge))
        .and_then(|value| {
            value
                .as_i64()
                .or_else(|| value.as_f64().map(|float| float as i64))
        });
    if let Some(milliseconds) = from_offsets {
        return milliseconds;
    }
    item.get("timestamps")
        .and_then(|stamps| stamps.get(edge))
        .and_then(Value::as_str)
        .and_then(|stamp| CLOCK_STAMP.captures(stamp.trim()))
        .map_or(0, |captures| {
            let number = |index: usize| captures[index].parse::<i64>().unwrap_or(0);
            let fraction = format!("{:0<3}", &captures[4]).parse::<i64>().unwrap_or(0);
            ((number(1) * 60 + number(2)) * 60 + number(3)) * 1000 + fraction
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::model::DocumentLanguage;

    const RU: Labels = Labels(DocumentLanguage::Ru);
    const EN: Labels = Labels(DocumentLanguage::En);

    fn info() -> RunInfo {
        RunInfo {
            file_name: "встреча.mp4".to_string(),
            duration_s: 5.0 * 3600.0 + 61.9,
            language: "ru".to_string(),
            model_title: "GigaAM-Multilingual-v2 q8_0".to_string(),
            finished_utc: "2026-12-09T23:10:05Z".to_string(),
            elapsed_s: Some(3725.4),
        }
    }

    fn item(start: i64, end: i64, text: &str, speaker: Option<u32>) -> Value {
        let mut data = json!({"offsets": {"from": start, "to": end}, "text": text});
        if let Some(speaker) = speaker {
            data["speaker"] = json!(format!("(speaker {speaker}) "));
        }
        data
    }

    fn transcript(items: Vec<Value>) -> Transcript {
        Transcript::from_crispasr(&json!({ "transcription": items }))
    }

    #[test]
    fn clock_keeps_hours_past_a_day_of_minutes() {
        assert_eq!(clock(0.0), "00:00:00");
        assert_eq!(clock(5.0 * 3600.0 + 61.9), "05:01:01");
        assert_eq!(clock(100.0 * 3600.0), "100:00:00");
        assert_eq!(clock(-4.0), "00:00:00");
        assert_eq!(clock(f64::NAN), "00:00:00");
    }

    #[test]
    fn parses_speakers_sorts_and_drops_empty_text() {
        let parsed = transcript(vec![
            item(5000, 7000, "  второй  ", Some(1)),
            item(1000, 4000, " Первый.", Some(0)),
            item(8000, 9000, "   ", Some(0)),
        ]);
        let texts: Vec<_> = parsed
            .segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect();
        assert_eq!(texts, ["Первый.", "второй"]);
        let speakers: Vec<_> = parsed
            .segments
            .iter()
            .map(|segment| segment.speaker)
            .collect();
        assert_eq!(speakers, [Some(0), Some(1)]);
        assert_eq!(parsed.speaking_time(), BTreeMap::from([(0, 3.0), (1, 2.0)]));
    }

    #[test]
    fn missing_fields_are_tolerated() {
        let parsed = Transcript::from_crispasr(&json!({
            "transcription": [
                {"text": "no offsets"},
                {"timestamps": {"from": "00:00:01,500", "to": "00:00:02,000"}, "text": "stamps"},
                {"offsets": {"from": 10.0, "to": 20.7}, "text": "floats", "speaker": null},
                {"offsets": {"from": 1}},
            ]
        }));
        let starts: Vec<_> = parsed
            .segments
            .iter()
            .map(|segment| segment.start_ms)
            .collect();
        assert_eq!(starts, [0, 10, 1500]);
        assert!(Transcript::from_crispasr(&json!({})).segments.is_empty());
        assert!(
            Transcript::from_crispasr(&json!({"transcription": 5}))
                .segments
                .is_empty()
        );
    }

    #[test]
    fn markdown_names_the_speaker_once_per_turn() {
        let parsed = transcript(vec![
            item(2000, 4000, "Привет.", Some(0)),
            item(4500, 6000, "Как дела?", Some(0)),
            item(3_725_000, 3_726_000, "Хорошо.", Some(1)),
        ]);
        let markdown = parsed.markdown(&info(), RU);
        assert!(markdown.contains("# Транскрипт: встреча.mp4"));
        assert!(markdown.contains("- Длительность: 05:01:01"));
        assert!(markdown.contains("2026-12-09T23:10:05Z (UTC), за 01:02:05"));
        assert!(markdown.contains("Спикер 1 — 00:00:03, Спикер 2 — 00:00:01"));
        assert_eq!(markdown.matches("**Спикер 1**").count(), 1);
        assert!(markdown.contains("**Спикер 1** · `00:00:02`\n\nПривет."));
        assert!(markdown.contains("`00:00:04` Как дела?"));
        assert!(markdown.contains("**Спикер 2** · `01:02:05`\n\nХорошо."));
        assert!(markdown.contains("> «Спикер N» — голос"));
    }

    #[test]
    fn markdown_in_english_uses_english_labels() {
        let parsed = transcript(vec![item(2000, 4000, "Hello.", Some(0))]);
        let markdown = parsed.markdown(&info(), EN);
        assert!(markdown.starts_with("# Transcript: встреча.mp4\n"));
        assert!(markdown.contains("- File: `встреча.mp4`"));
        assert!(markdown.contains("- Duration: 05:01:01"));
        assert!(markdown.contains("- Speakers: Speaker 1 — 00:00:02"));
        assert!(markdown.contains("- Transcribed: 2026-12-09T23:10:05Z (UTC), in 01:02:05"));
        assert!(markdown.contains("**Speaker 1** · `00:00:02`\n\nHello."));
        assert!(markdown.contains("> \"Speaker N\" is a voice the program told apart by itself"));
    }

    #[test]
    fn without_speakers_there_are_no_labels() {
        let parsed = transcript(vec![item(0, 1000, " one", None)]);
        assert!(!parsed.has_speakers());
        assert!(
            parsed
                .markdown(&info(), RU)
                .contains("- Говорящие: не разделялись")
        );
        assert!(
            parsed
                .markdown(&info(), EN)
                .contains("- Speakers: not separated")
        );
        assert!(parsed.plain_text(&info(), RU).ends_with("[00:00:00] one\n"));
    }

    #[test]
    fn without_an_elapsed_time_the_made_line_has_none() {
        let mut no_time = info();
        no_time.elapsed_s = None;
        let parsed = transcript(vec![item(0, 1000, "x", None)]);
        assert!(
            parsed
                .markdown(&no_time, EN)
                .contains("- Transcribed: 2026-12-09T23:10:05Z (UTC)\n")
        );
    }

    #[test]
    fn plain_text_has_a_line_per_segment_with_the_speaker() {
        let parsed = transcript(vec![item(61_000, 62_000, "Да.", Some(2))]);
        let text = parsed.plain_text(&info(), RU);
        assert!(text.contains("[00:01:01] Спикер 3: Да."));
        assert!(text.starts_with(
            "Транскрипт: встреча.mp4\nЯзык: ru; Модель: GigaAM-Multilingual-v2 q8_0; Распознано: 2026-12-09T23:10:05Z (UTC)\n\n"
        ));
        let english = parsed.plain_text(&info(), EN);
        assert!(english.contains("[00:01:01] Speaker 3: Да."));
        assert!(
            english.contains("Language: ru; Model: GigaAM-Multilingual-v2 q8_0; Transcribed: ")
        );
    }

    #[test]
    fn timed_lines_are_one_per_segment() {
        let parsed = transcript(vec![
            item(0, 1, "a", None),
            item(61_000, 62_000, "b", Some(0)),
        ]);
        assert_eq!(parsed.timed_lines(), "[00:00:00] a\n[00:01:01] b");
    }
}
