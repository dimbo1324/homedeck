use std::path::PathBuf;

use super::*;
use crate::process::Outcome;
use crate::testing::ScriptedLauncher;

fn media(text: &str) -> (Option<f64>, u32) {
    match parse_probe(text) {
        Probe::Media {
            duration_secs,
            audio_tracks,
        } => (duration_secs, audio_tracks),
        Probe::NotMedia => panic!("not media: {text}"),
        Probe::Unreadable(reason) => panic!("unreadable: {reason}"),
    }
}

fn exit(code: i32) -> Outcome {
    Outcome {
        code: Some(code),
        ..Outcome::default()
    }
}

#[test]
fn a_duration_may_be_a_json_number_or_a_padded_string() {
    assert_eq!(
        media(r#"{"streams":[{"index":0}],"format":{"duration":12.5}}"#),
        (Some(12.5), 1)
    );
    assert_eq!(
        media(r#"{"streams":[{"index":0}],"format":{"duration":" 7.25 "}}"#),
        (Some(7.25), 1)
    );
    assert_eq!(
        media(r#"{"streams":[{"index":0}],"format":{"duration":"0.000000"}}"#),
        (Some(0.0), 1)
    );
}

#[test]
fn a_duration_that_is_not_a_finite_nonnegative_number_is_unknown() {
    for duration in [
        "\"-3\"", "\"NaN\"", "\"inf\"", "\"abc\"", "\"\"", "null", "true", "[]", "-1",
    ] {
        let text = format!(r#"{{"streams":[{{"index":0}}],"format":{{"duration":{duration}}}}}"#);
        assert_eq!(media(&text), (None, 1), "{duration}");
    }
}

#[test]
fn a_file_without_a_format_or_streams_is_media_with_no_tracks_and_no_duration() {
    assert_eq!(media("{}"), (None, 0));
    assert_eq!(media(r#"{"streams": []}"#), (None, 0));
    assert_eq!(media(r#"{"streams": "none", "format": 5}"#), (None, 0));
    assert_eq!(media(r#"{"format": {}}"#), (None, 0));
}

#[test]
fn every_audio_stream_counts_as_a_track() {
    let streams = (0..7)
        .map(|index| format!(r#"{{"index":{index}}}"#))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(media(&format!(r#"{{"streams":[{streams}]}}"#)).1, 7);
}

#[test]
fn text_around_the_json_is_ignored() {
    let noisy = "warning: something\n{\"streams\":[{\"index\":0}],\"format\":{\"duration\":\"3\"}}\ntrailing";
    assert_eq!(media(noisy), (Some(3.0), 1));
}

#[test]
fn text_that_only_looks_like_json_is_not_media() {
    for text in [
        "",
        "   ",
        "}",
        "{",
        "} {",
        "{ \"a\": }",
        "{\"a\": 1} {\"b\": 2}",
        "[1, 2]",
    ] {
        assert!(matches!(parse_probe(text), Probe::NotMedia), "{text:?}");
    }
}

#[test]
fn a_probe_of_a_good_file_reads_what_ffprobe_printed() {
    let launcher = ScriptedLauncher::new(
        &[
            "{",
            "  \"streams\": [{\"index\": 0}, {\"index\": 1}],",
            "  \"format\": {\"duration\": \"90.5\"}",
            "}",
        ],
        exit(0),
    );
    let result = probe(
        &launcher,
        Path::new("ffprobe"),
        Path::new("/in/a.mp3"),
        &CancellationToken::new(),
    );
    assert!(matches!(
        result,
        Probe::Media {
            duration_secs: Some(90.5),
            audio_tracks: 2
        }
    ));
}

#[test]
fn a_probe_that_exits_nonzero_is_not_media() {
    let launcher = ScriptedLauncher::new(&["Invalid data found"], exit(1));
    let result = probe(
        &launcher,
        Path::new("ffprobe"),
        Path::new("/in/a.txt"),
        &CancellationToken::new(),
    );
    assert!(matches!(result, Probe::NotMedia));
}

#[test]
fn a_probe_that_times_out_or_cannot_start_is_unreadable_with_a_reason() {
    let timed_out = ScriptedLauncher::new(
        &[],
        Outcome {
            code: None,
            cancelled: false,
            timed_out: true,
        },
    );
    let Probe::Unreadable(reason) = probe(
        &timed_out,
        Path::new("ffprobe"),
        Path::new("/in/a.mp3"),
        &CancellationToken::new(),
    ) else {
        panic!("not unreadable");
    };
    assert_eq!(reason, "ffprobe timed out");

    let Probe::Unreadable(reason) = probe(
        &ScriptedLauncher::failing_to_start(),
        Path::new("ffprobe"),
        Path::new("/in/a.mp3"),
        &CancellationToken::new(),
    ) else {
        panic!("not unreadable");
    };
    assert!(reason.starts_with("cannot run ffprobe"));
}

#[test]
fn the_probe_command_asks_for_audio_only_as_json_and_keeps_the_path_whole() {
    let source = PathBuf::from("/in/Моя запись (1).mp4");
    let spec = probe_spec(Path::new("ffprobe"), &source);
    assert_eq!(spec.args.last().unwrap(), "/in/Моя запись (1).mp4");
    let position = spec.args.iter().position(|arg| arg == "-select_streams");
    assert_eq!(spec.args[position.unwrap() + 1], "a");
    assert!(spec.args.windows(2).any(|pair| pair == ["-of", "json"]));
    assert_eq!(spec.timeout, Some(PROBE_TIMEOUT));
}

#[test]
fn a_window_of_zero_still_seeks_and_the_track_picks_the_stream() {
    let spec = extract_spec(
        Path::new("ffmpeg"),
        Path::new("/in/a b.mp4"),
        3,
        Path::new("/w/f.wav"),
        Some((0, 90)),
        false,
    );
    assert_eq!(&spec.args[4..8], ["-ss", "0", "-t", "90"]);
    assert!(spec.args.windows(2).any(|pair| pair == ["-map", "0:a:3"]));
    assert!(spec.args.contains(&"/in/a b.mp4".to_string()));
}

#[test]
fn the_extraction_always_overwrites_never_reads_the_keyboard_and_drops_video() {
    let spec = extract_spec(
        Path::new("ffmpeg"),
        Path::new("/in/a.mp4"),
        0,
        Path::new("/w/a.wav"),
        None,
        true,
    );
    for flag in ["-nostdin", "-y", "-vn"] {
        assert!(spec.args.contains(&flag.to_string()), "{flag}");
    }
    assert!(spec.args.windows(2).any(|pair| pair == ["-ac", "1"]));
    assert!(spec.args.windows(2).any(|pair| pair == ["-ar", "16000"]));
    assert!(
        spec.args
            .windows(2)
            .any(|pair| pair == ["-c:a", "pcm_s16le"])
    );
    assert_eq!(spec.args.last().unwrap(), "/w/a.wav");
    assert_eq!(spec.timeout, None);
}

#[test]
fn the_probe_timeout_is_a_minute() {
    assert_eq!(PROBE_TIMEOUT, Duration::from_secs(60));
}
