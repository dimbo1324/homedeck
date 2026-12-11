use std::path::Path;
use std::time::Duration;

use homedeck_core::CancellationToken;

use crate::process::{CommandSpec, Launcher};

const PROBE_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) enum Probe {
    Media {
        duration_secs: Option<f64>,
        audio_tracks: u32,
    },
    NotMedia,
    Unreadable(String),
}

pub(crate) fn probe_spec(ffprobe: &Path, source: &Path) -> CommandSpec {
    CommandSpec::new(
        ffprobe,
        vec![
            "-v".to_string(),
            "error".to_string(),
            "-select_streams".to_string(),
            "a".to_string(),
            "-show_entries".to_string(),
            "format=duration:stream=index".to_string(),
            "-of".to_string(),
            "json".to_string(),
            source.to_string_lossy().into_owned(),
        ],
    )
    .with_timeout(PROBE_TIMEOUT)
}

pub(crate) fn probe(
    launcher: &dyn Launcher,
    ffprobe: &Path,
    source: &Path,
    cancel: &CancellationToken,
) -> Probe {
    let spec = probe_spec(ffprobe, source);
    let mut text = String::new();
    let outcome = launcher.run(&spec, cancel, &mut |_| {}, &mut |line| {
        text.push_str(line);
        text.push('\n');
    });
    match outcome {
        Err(error) => Probe::Unreadable(format!("cannot run ffprobe: {error}")),
        Ok(outcome) if outcome.timed_out => Probe::Unreadable("ffprobe timed out".to_string()),
        Ok(outcome) if !outcome.succeeded() => Probe::NotMedia,
        Ok(_) => parse_probe(&text),
    }
}

pub(crate) fn parse_probe(text: &str) -> Probe {
    let Some(start) = text.find('{') else {
        return Probe::NotMedia;
    };
    let Some(end) = text.rfind('}').filter(|end| *end > start) else {
        return Probe::NotMedia;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text[start..=end]) else {
        return Probe::NotMedia;
    };
    let audio_tracks = value
        .get("streams")
        .and_then(|streams| streams.as_array())
        .map_or(0, |streams| streams.len() as u32);
    let duration_secs = value
        .get("format")
        .and_then(|format| format.get("duration"))
        .and_then(|duration| match duration {
            serde_json::Value::String(text) => text.trim().parse::<f64>().ok(),
            serde_json::Value::Number(number) => number.as_f64(),
            _ => None,
        })
        .filter(|duration| duration.is_finite() && *duration >= 0.0);
    Probe::Media {
        duration_secs,
        audio_tracks,
    }
}

/// Speech clean-up, all filters of a stock ffmpeg build: rumble and hum below 80 Hz cut,
/// hiss above 7.5 kHz cut, steady background noise reduced, and loudness levelled frame by
/// frame so quiet dialogue reaches the engine as loud as the rest.
pub(crate) const CLEAN_AUDIO_FILTER: &str =
    "highpass=f=80,lowpass=f=7500,afftdn=nf=-25,dynaudnorm=f=250:g=15:p=0.9";

/// Mono, 16 kHz, 16-bit WAV of one audio track: the only shape the engine reads.
pub(crate) fn extract_spec(
    ffmpeg: &Path,
    source: &Path,
    track: u32,
    target: &Path,
    window: Option<(u32, u32)>,
    clean: bool,
) -> CommandSpec {
    let mut args: Vec<String> = ["-nostdin", "-v", "error", "-y"]
        .into_iter()
        .map(str::to_string)
        .collect();
    if let Some((start_secs, length_secs)) = window {
        args.extend([
            "-ss".to_string(),
            start_secs.to_string(),
            "-t".to_string(),
            length_secs.to_string(),
        ]);
    }
    args.extend([
        "-i".to_string(),
        source.to_string_lossy().into_owned(),
        "-map".to_string(),
        format!("0:a:{track}"),
        "-vn".to_string(),
    ]);
    if clean {
        args.extend(["-af".to_string(), CLEAN_AUDIO_FILTER.to_string()]);
    }
    args.extend([
        "-ac".to_string(),
        "1".to_string(),
        "-ar".to_string(),
        "16000".to_string(),
        "-c:a".to_string(),
        "pcm_s16le".to_string(),
        target.to_string_lossy().into_owned(),
    ]);
    CommandSpec::new(ffmpeg, args)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn the_extraction_command_is_the_standalone_tools() {
        let spec = extract_spec(
            Path::new("ffmpeg"),
            Path::new("/in/a.mp4"),
            1,
            &PathBuf::from("/work/audio.wav"),
            None,
            false,
        );
        assert_eq!(
            spec.args,
            [
                "-nostdin",
                "-v",
                "error",
                "-y",
                "-i",
                "/in/a.mp4",
                "-map",
                "0:a:1",
                "-vn",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-c:a",
                "pcm_s16le",
                "/work/audio.wav"
            ]
        );
    }

    #[test]
    fn a_fragment_seeks_before_the_input() {
        let spec = extract_spec(
            Path::new("ffmpeg"),
            Path::new("/in/a.mp4"),
            0,
            Path::new("/work/a.wav"),
            Some((30, 90)),
            false,
        );
        assert_eq!(&spec.args[4..8], ["-ss", "30", "-t", "90"]);
        assert_eq!(spec.args[8], "-i");
    }

    #[test]
    fn clean_up_filters_the_track_before_it_is_made_mono_and_16_khz() {
        let spec = extract_spec(
            Path::new("ffmpeg"),
            Path::new("/in/a.mkv"),
            2,
            Path::new("/work/a.wav"),
            Some((0, 90)),
            true,
        );
        let filter = spec.args.iter().position(|arg| arg == "-af").unwrap();
        assert_eq!(spec.args[filter + 1], CLEAN_AUDIO_FILTER);
        let mono = spec.args.iter().position(|arg| arg == "-ac").unwrap();
        let input = spec.args.iter().position(|arg| arg == "-i").unwrap();
        assert!(input < filter && filter < mono);
        assert_eq!(spec.args.last().unwrap(), "/work/a.wav");
        assert_eq!(spec.args.iter().filter(|arg| *arg == "-af").count(), 1);
    }

    #[test]
    fn without_clean_up_no_filter_is_applied() {
        let spec = extract_spec(
            Path::new("ffmpeg"),
            Path::new("/in/a.mp3"),
            0,
            Path::new("/work/a.wav"),
            None,
            false,
        );
        assert!(
            !spec
                .args
                .iter()
                .any(|arg| arg == "-af" || arg == "-filter:a")
        );
    }

    #[test]
    fn a_probe_reads_the_duration_and_counts_audio_streams() {
        let json = "{\n \"programs\": [],\n \"streams\": [{\"index\": 1},{\"index\": 2}],\n \"format\": {\"duration\": \"61.250000\"}\n}";
        let Probe::Media {
            duration_secs,
            audio_tracks,
        } = parse_probe(json)
        else {
            panic!("not media");
        };
        assert_eq!(duration_secs, Some(61.25));
        assert_eq!(audio_tracks, 2);
    }

    #[test]
    fn a_missing_duration_is_unknown_and_garbage_is_not_media() {
        assert!(matches!(
            parse_probe("{\"streams\":[{\"index\":0}],\"format\":{\"duration\":\"N/A\"}}"),
            Probe::Media {
                duration_secs: None,
                audio_tracks: 1
            }
        ));
        assert!(matches!(parse_probe("oops"), Probe::NotMedia));
        assert!(matches!(parse_probe("{ nope }"), Probe::NotMedia));
    }
}

#[cfg(test)]
mod extra_tests;
