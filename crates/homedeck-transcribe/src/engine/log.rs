use std::sync::LazyLock;

use regex::Regex;

use crate::MAX_LOG_MESSAGE_CHARS;
use crate::documents::clock;
use crate::model::Stage;

// The patterns are constants that the tests below exercise, so compiling them cannot fail.
static PROGRESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"progress\s*=\s*(\d+(?:\.\d+)?)\s*%").expect("a fixed, valid pattern")
});
static SEGMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\s*\[(\d+):(\d{2}):(\d{2})[.,](\d{1,3})\s*-->\s*(\d+):(\d{2}):(\d{2})[.,](\d{1,3})\]\s*(.*)$",
    )
    .expect("a fixed, valid pattern")
});
static SPEAKER_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\(speaker\s+\d+\)\s*").expect("a fixed, valid pattern"));
static AUDIO_LENGTH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"crispasr: audio:.*\((\d+(?:\.\d+)?)\s*s\)").expect("a fixed, valid pattern")
});

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LogEvent {
    Stage(Stage),
    Progress {
        percent: f32,
        processed_secs: Option<f64>,
    },
    Phrase(String),
    Duration(f64),
}

/// Reads the engine's output line by line. Stages only move forward: the order the engine
/// goes through them is loading, voice detection, telling speakers apart, recognising.
pub(crate) struct LogParser {
    duration_secs: Option<f64>,
    rank: u8,
    saw_progress_line: bool,
    best_percent: f32,
}

impl LogParser {
    pub(crate) fn new(duration_secs: Option<f64>) -> Self {
        Self {
            duration_secs,
            rank: rank(Stage::LoadingModel),
            saw_progress_line: false,
            best_percent: 0.0,
        }
    }

    pub(crate) fn feed(&mut self, line: &str) -> Vec<LogEvent> {
        let mut events = Vec::new();
        if let Some(captures) = SEGMENT.captures(line) {
            self.advance(Stage::Recognising, &mut events);
            let end = millis(&captures, 5);
            let text = SPEAKER_PREFIX
                .replace(captures[9].trim(), "")
                .trim()
                .to_string();
            if !self.saw_progress_line
                && let Some(duration) = self.duration_secs.filter(|duration| *duration > 0.0)
            {
                let seconds = end as f64 / 1000.0;
                self.report(seconds / duration * 100.0, Some(seconds), &mut events);
            }
            if !text.is_empty() {
                let stamp = clock(millis(&captures, 1) as f64 / 1000.0);
                events.push(LogEvent::Phrase(truncate(&format!("[{stamp}] {text}"))));
            }
            return events;
        }
        if let Some(captures) = PROGRESS.captures(line) {
            self.advance(Stage::Recognising, &mut events);
            self.saw_progress_line = true;
            if let Ok(percent) = captures[1].parse::<f64>() {
                let processed = self
                    .duration_secs
                    .map(|duration| duration * percent / 100.0);
                self.report(percent, processed, &mut events);
            }
            return events;
        }
        if self.duration_secs.is_none()
            && let Some(captures) = AUDIO_LENGTH.captures(line)
            && let Ok(seconds) = captures[1].parse::<f64>()
        {
            self.duration_secs = Some(seconds);
            events.push(LogEvent::Duration(seconds));
        }
        if line.contains("whisper_vad") {
            self.advance(Stage::DetectingSpeech, &mut events);
        } else if line.contains("[diarize]") || line.contains("wespeaker") {
            self.advance(Stage::SeparatingSpeakers, &mut events);
        }
        events
    }

    fn advance(&mut self, stage: Stage, events: &mut Vec<LogEvent>) {
        if rank(stage) > self.rank {
            self.rank = rank(stage);
            events.push(LogEvent::Stage(stage));
        }
    }

    fn report(&mut self, percent: f64, processed_secs: Option<f64>, events: &mut Vec<LogEvent>) {
        let percent = (percent.clamp(0.0, 100.0)) as f32;
        if percent > self.best_percent {
            self.best_percent = percent;
            events.push(LogEvent::Progress {
                percent,
                processed_secs,
            });
        }
    }
}

fn rank(stage: Stage) -> u8 {
    match stage {
        Stage::LoadingModel => 1,
        Stage::DetectingSpeech => 2,
        Stage::SeparatingSpeakers => 3,
        Stage::Recognising => 4,
        _ => 0,
    }
}

fn millis(captures: &regex::Captures<'_>, first: usize) -> u64 {
    let number = |index: usize| captures[index].parse::<u64>().unwrap_or(0);
    let fraction = format!("{:0<3}", &captures[first + 3]);
    let fraction = fraction.parse::<u64>().unwrap_or(0);
    ((number(first) * 60 + number(first + 1)) * 60 + number(first + 2)) * 1000 + fraction
}

pub(crate) fn truncate(text: &str) -> String {
    if text.chars().count() <= MAX_LOG_MESSAGE_CHARS {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(MAX_LOG_MESSAGE_CHARS - 1).collect();
    cut.push('…');
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL_LOG: &str = "crispasr 0.8.58 (git ce620b0c, Release) [backends: cpu,vulkan]
ggml_vulkan: Found 1 Vulkan devices:
ggml_vulkan: 0 = Intel(R) Arc(TM) Graphics (Intel Corporation) | uma: 1
gigaam: backend = Vulkan0
gigaam: zapformer d_model=1024
gigaam: 21 languages, default hint 'auto'
crispasr: audio: 720000 samples (45.0 s) @ 16000 Hz, 8 threads
whisper_vad_init_from_file_with_params: loading VAD model from '.../ggml-silero-v6.2.0.bin'
whisper_vad_segments_from_probs: VAD segment 0: start = 30.56, end = 31.68 (duration: 1.12)
wespeaker: resnet34 m_channels=32 embed=256 stats=2560 mels=80 (hamming window, cmn, int16-scale)
crispasr[diarize]: foxnose global pass — 1 turn(s) over 45.0 s
crispasr: transcribed 45.0s audio in 1.04s (43.5x realtime)
[00:00:30.720 --> 00:00:31.680]  (speaker 0) We're in hockey pad.";

    fn run(duration: Option<f64>, log: &str) -> Vec<LogEvent> {
        let mut parser = LogParser::new(duration);
        log.lines().flat_map(|line| parser.feed(line)).collect()
    }

    #[test]
    fn the_real_log_walks_the_stages_forward_and_yields_the_phrase() {
        let events = run(None, REAL_LOG);
        assert_eq!(
            events,
            vec![
                LogEvent::Duration(45.0),
                LogEvent::Stage(Stage::DetectingSpeech),
                LogEvent::Stage(Stage::SeparatingSpeakers),
                LogEvent::Stage(Stage::Recognising),
                LogEvent::Progress {
                    percent: (31.68f64 / 45.0 * 100.0) as f32,
                    processed_secs: Some(31.68),
                },
                LogEvent::Phrase("[00:00:30] We're in hockey pad.".to_string()),
            ]
        );
    }

    #[test]
    fn a_known_duration_is_not_replaced_by_the_engines() {
        let events = run(Some(50.0), REAL_LOG);
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, LogEvent::Duration(_)))
        );
    }

    #[test]
    fn progress_lines_set_the_percent_and_silence_the_segment_estimate() {
        let mut parser = LogParser::new(Some(100.0));
        let first = parser.feed("whisper_vad: probs");
        assert_eq!(first, vec![LogEvent::Stage(Stage::DetectingSpeech)]);
        let second = parser.feed("crispasr: progress = 25%");
        assert_eq!(
            second,
            vec![
                LogEvent::Stage(Stage::Recognising),
                LogEvent::Progress {
                    percent: 25.0,
                    processed_secs: Some(25.0)
                }
            ]
        );
        let third = parser.feed("[00:01:30.000 --> 00:01:35.500]  hello");
        assert_eq!(
            third,
            vec![LogEvent::Phrase("[00:01:30] hello".to_string())]
        );
        assert!(parser.feed("progress =  25%").is_empty());
        assert_eq!(parser.feed("progress = 40%").len(), 1);
    }

    #[test]
    fn a_stage_never_goes_back() {
        let mut parser = LogParser::new(None);
        parser.feed("progress = 10%");
        assert!(parser.feed("whisper_vad_segments_from_probs: x").is_empty());
        assert!(parser.feed("crispasr[diarize]: pass").is_empty());
    }

    #[test]
    fn a_segment_without_a_duration_reports_no_percent() {
        let events = run(None, "[00:00:01.000 --> 00:00:02.000] text");
        assert_eq!(
            events,
            vec![
                LogEvent::Stage(Stage::Recognising),
                LogEvent::Phrase("[00:00:01] text".to_string())
            ]
        );
    }

    #[test]
    fn long_phrases_are_cut_to_the_console_limit() {
        let long = "a".repeat(MAX_LOG_MESSAGE_CHARS * 2);
        let events = run(None, &format!("[00:00:01.000 --> 00:00:02.000] {long}"));
        let Some(LogEvent::Phrase(message)) = events.last() else {
            panic!("no phrase");
        };
        assert_eq!(message.chars().count(), MAX_LOG_MESSAGE_CHARS);
    }

    #[test]
    fn comma_milliseconds_and_unrelated_lines_are_tolerated() {
        let events = run(
            Some(10.0),
            "[00:00:01,500 --> 00:00:02,000]  (speaker 12) ok\nrandom noise",
        );
        assert!(events.contains(&LogEvent::Phrase("[00:00:01] ok".to_string())));
    }
}
