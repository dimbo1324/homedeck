use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

#[derive(Debug, Args)]
pub(crate) struct TranscribeArgs {
    #[command(subcommand)]
    pub command: TranscribeCommand,
}

#[derive(Debug, Subcommand)]
pub(crate) enum TranscribeCommand {
    /// Transcribe recordings into Markdown, text, PDF and JSON. Give files, or folders
    /// to search for MP3, MP4, M4A, WAV and MKV. Local only.
    Run(TranscribeRunArgs),
    /// Show the tools folder, the engine, the models and whether a run can start. Local
    /// only.
    Status(TranscribeToolsArgs),
    /// Ask GitHub and Hugging Face whether a newer engine, model or catalog is published;
    /// with --apply, download, verify and install it. The only command here that reaches
    /// the network.
    Updates(TranscribeUpdatesArgs),
    /// Put back the engine build or model file the last update replaced.
    Rollback(TranscribeRollbackArgs),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum TranscribeFormat {
    Md,
    Txt,
    Pdf,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum DocumentLanguageArg {
    En,
    Ru,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum SpeechDetectionArg {
    /// No detection: the whole recording in overlapping chunks, nothing skipped.
    Off,
    /// Keeps quiet and short speech: for soft or distant voices.
    Sensitive,
    /// The engine's own settings.
    Standard,
    /// Passes over weak sound: for noise and music turned into words.
    Strict,
}

#[derive(Debug, Args)]
pub(crate) struct TranscribeRunArgs {
    /// Recordings, or folders to search for them.
    #[arg(required = true, value_name = "PATH")]
    pub paths: Vec<PathBuf>,

    /// The language spoken, as two letters (ru, en, de, es, pt, ...). The engine does not
    /// guess it.
    #[arg(short = 'l', long, value_name = "CODE")]
    pub language: String,

    /// A catalog model id instead of the one chosen for the language.
    #[arg(long, value_name = "ID")]
    pub model: Option<String>,

    /// Exactly this many people speak.
    #[arg(long, value_name = "N", conflicts_with_all = ["max_speakers", "no_speakers"])]
    pub speakers: Option<u32>,

    /// The most speakers to look for when counting them (default 8).
    #[arg(long, value_name = "N", conflicts_with = "no_speakers")]
    pub max_speakers: Option<u32>,

    /// Do not tell speakers apart.
    #[arg(long)]
    pub no_speakers: bool,

    /// The audio track to use, from 0.
    #[arg(long, value_name = "N", default_value_t = 0)]
    pub track: u32,

    /// Names and terms, one per line, for a model that takes them.
    #[arg(long, value_name = "FILE")]
    pub hotwords: Option<PathBuf>,

    /// How speech is found before it is recognised. Passages it misses are missing from
    /// the text: try `sensitive` or `off` when phrases drop out.
    #[arg(long, value_enum, value_name = "LEVEL", default_value = "standard")]
    pub speech: SpeechDetectionArg,

    /// Clean the audio for speech first: rumble and hiss cut, noise reduced, quiet
    /// dialogue levelled up.
    #[arg(long)]
    pub clean_audio: bool,

    /// Use the processor only, never the GPU.
    #[arg(long)]
    pub cpu: bool,

    /// The folder results go into. Default: the Desktop.
    #[arg(long, value_name = "DIR")]
    pub out: Option<PathBuf>,

    /// Recordings transcribed at the same time, 1 to 10.
    #[arg(short = 'j', long, value_name = "N", default_value_t = 1)]
    pub jobs: u32,

    /// Processor threads per recording. Default: shared evenly.
    #[arg(long, value_name = "N")]
    pub threads: Option<u32>,

    /// Documents to write (comma-separated). Default: all four.
    #[arg(long, value_name = "FORMAT", value_delimiter = ',', value_enum)]
    pub formats: Vec<TranscribeFormat>,

    /// Search only the folders given, not their subfolders.
    #[arg(long)]
    pub no_recursive: bool,

    /// The language of the labels inside the documents.
    #[arg(long, value_enum, default_value = "en")]
    pub document_language: DocumentLanguageArg,

    /// The tools folder (engine, models). Default: the saved setting, then
    /// HOMEDECK_TRANSCRIBE_TOOLS, then TRANSCRIBE_TOOLS, then ~/tools/transcribe.
    #[arg(long, value_name = "DIR")]
    pub tools: Option<PathBuf>,

    /// Show what would be transcribed, where, and with which model; do nothing.
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Args)]
pub(crate) struct TranscribeToolsArgs {
    /// The tools folder. Default: as for `run`.
    #[arg(long, value_name = "DIR")]
    pub tools: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub(crate) struct TranscribeUpdatesArgs {
    /// The tools folder. Default: as for `run`.
    #[arg(long, value_name = "DIR")]
    pub tools: Option<PathBuf>,

    /// Install everything that is newer or missing, after verifying each file.
    #[arg(long)]
    pub apply: bool,
}

#[derive(Debug, Args)]
pub(crate) struct TranscribeRollbackArgs {
    /// `engine-gpu`, `engine-cpu`, or a model's catalog id.
    #[arg(value_name = "TARGET")]
    pub target: String,

    /// The tools folder. Default: as for `run`.
    #[arg(long, value_name = "DIR")]
    pub tools: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use clap::error::ErrorKind;
    use homedeck_transcribe::{
        Device, DocumentLanguage, OutputFormat, SpeakerMode, SpeechDetection,
    };

    use super::*;
    use crate::cli::{Cli, Command};
    use crate::commands::transcribe::options_from;

    fn parse(args: &[&str]) -> Result<TranscribeCommand, clap::Error> {
        let argv = ["homedeck", "transcribe"]
            .into_iter()
            .chain(args.iter().copied());
        Cli::try_parse_from(argv).map(|cli| match cli.command {
            Command::Transcribe(args) => args.command,
            other => panic!("parsed as {other:?}"),
        })
    }

    fn run_args(args: &[&str]) -> Result<TranscribeRunArgs, clap::Error> {
        let mut full = vec!["run"];
        full.extend_from_slice(args);
        parse(&full).map(|command| match command {
            TranscribeCommand::Run(run) => run,
            other => panic!("parsed as {other:?}"),
        })
    }

    fn refused(args: &[&str]) -> ErrorKind {
        match run_args(args) {
            Ok(parsed) => panic!("accepted: {parsed:?}"),
            Err(error) => error.kind(),
        }
    }

    #[test]
    fn the_defaults_are_subfolders_on_one_job_track_zero_and_english_labels() {
        let args = run_args(&["a.mp3", "-l", "ru"]).unwrap();
        assert!(!args.no_recursive);
        assert_eq!(args.jobs, 1);
        assert_eq!(args.track, 0);
        assert!(!args.cpu && !args.dry_run && !args.no_speakers);
        assert!(args.out.is_none() && args.tools.is_none() && args.model.is_none());
        assert!(args.speakers.is_none() && args.max_speakers.is_none() && args.threads.is_none());
        assert!(args.formats.is_empty());
        assert_eq!(args.document_language, DocumentLanguageArg::En);
    }

    #[test]
    fn the_default_destination_is_the_desktop_and_every_format_is_written() {
        let options = options_from(
            &run_args(&["a.mp3", "-l", "ru"]).unwrap(),
            &Default::default(),
        );
        match (options, homedeck_core::desktop_dir()) {
            (Ok(options), Some(desktop)) => {
                assert_eq!(options.destination, Some(desktop));
                assert!(options.recursive);
                assert_eq!(options.parallel, 1);
                assert_eq!(options.formats.len(), OutputFormat::ALL.len());
                assert_eq!(options.device, Device::Auto);
                assert_eq!(options.document_language, DocumentLanguage::En);
            }
            (Err(error), None) => assert!(error.to_string().contains("--out")),
            (other, desktop) => panic!("{other:?} with the desktop at {desktop:?}"),
        }
    }

    #[test]
    fn paths_may_be_several_and_at_least_one_is_required() {
        let args = run_args(&["a.mp3", "b.wav", "folder", "-l", "en"]).unwrap();
        assert_eq!(args.paths.len(), 3);
        assert_eq!(refused(&["-l", "ru"]), ErrorKind::MissingRequiredArgument);
        assert_eq!(refused(&[]), ErrorKind::MissingRequiredArgument);
    }

    #[test]
    fn the_language_is_required_and_takes_a_value() {
        assert_eq!(refused(&["a.mp3"]), ErrorKind::MissingRequiredArgument);
        assert_eq!(refused(&["a.mp3", "-l"]), ErrorKind::InvalidValue);
        assert!(run_args(&["a.mp3", "--language", "de"]).is_ok());
    }

    #[test]
    fn jobs_threads_track_and_speakers_must_be_whole_numbers() {
        for flag in ["-j", "--threads", "--track", "--speakers", "--max-speakers"] {
            assert_eq!(
                refused(&["a.mp3", "-l", "ru", flag, "many"]),
                ErrorKind::ValueValidation,
                "{flag}"
            );
            assert_eq!(
                refused(&["a.mp3", "-l", "ru", flag, "-1"]),
                ErrorKind::UnknownArgument,
                "{flag}"
            );
        }
        assert_eq!(
            refused(&["a.mp3", "-l", "ru", "-j", "1.5"]),
            ErrorKind::ValueValidation
        );
    }

    #[test]
    fn the_range_of_jobs_is_checked_later_by_the_crate_not_by_the_parser() {
        for jobs in ["0", "11", "4294967295"] {
            let args = run_args(&["a.mp3", "-l", "ru", "-j", jobs]).unwrap();
            assert_eq!(args.jobs, jobs.parse::<u32>().unwrap());
        }
    }

    #[test]
    fn speaker_flags_conflict_in_every_pairing_that_makes_no_sense() {
        let pairs = [
            ["--speakers", "2", "--no-speakers"],
            ["--speakers", "2", "--max-speakers"],
            ["--max-speakers", "4", "--no-speakers"],
        ];
        for pair in pairs {
            let mut args = vec!["a.mp3", "-l", "ru"];
            args.extend(pair);
            if pair[2] == "--max-speakers" {
                args.push("3");
            }
            assert_eq!(refused(&args), ErrorKind::ArgumentConflict, "{pair:?}");
        }
    }

    #[test]
    fn speaker_modes_reach_the_options() {
        let out = std::env::temp_dir().to_string_lossy().into_owned();
        let speakers = |extra: &[&str]| {
            let mut args = vec!["a.mp3", "-l", "ru", "--out", &out];
            args.extend_from_slice(extra);
            options_from(&run_args(&args).unwrap(), &Default::default())
                .unwrap()
                .speakers
        };
        assert_eq!(speakers(&["--no-speakers"]), SpeakerMode::Off);
        assert_eq!(
            speakers(&["--speakers", "2"]),
            SpeakerMode::Exact { count: 2 }
        );
        assert_eq!(
            speakers(&["--max-speakers", "5"]),
            SpeakerMode::Auto { max: 5 }
        );
        assert_eq!(
            speakers(&[]),
            SpeakerMode::Auto {
                max: homedeck_transcribe::DEFAULT_MAX_SPEAKERS
            }
        );
    }

    #[test]
    fn formats_are_a_comma_separated_list_of_known_names() {
        let args = run_args(&["a.mp3", "-l", "ru", "--formats", "md,txt,pdf,json"]).unwrap();
        assert_eq!(
            args.formats,
            [
                TranscribeFormat::Md,
                TranscribeFormat::Txt,
                TranscribeFormat::Pdf,
                TranscribeFormat::Json
            ]
        );
        assert_eq!(
            refused(&["a.mp3", "-l", "ru", "--formats", "md,docx"]),
            ErrorKind::InvalidValue
        );
        assert_eq!(
            refused(&["a.mp3", "-l", "ru", "--formats", "MD"]),
            ErrorKind::InvalidValue
        );
    }

    #[test]
    fn a_duplicated_format_is_written_once() {
        let out = std::env::temp_dir().to_string_lossy().into_owned();
        let args =
            run_args(&["a.mp3", "-l", "ru", "--out", &out, "--formats", "md,md,txt"]).unwrap();
        let options = options_from(&args, &Default::default()).unwrap();
        assert_eq!(options.formats.len(), 2);
    }

    #[test]
    fn the_document_language_is_english_or_russian_only() {
        assert_eq!(
            refused(&["a.mp3", "-l", "ru", "--document-language", "de"]),
            ErrorKind::InvalidValue
        );
        let args = run_args(&["a.mp3", "-l", "ru", "--document-language", "ru"]).unwrap();
        assert_eq!(args.document_language, DocumentLanguageArg::Ru);
    }

    #[test]
    fn a_language_is_trimmed_and_lowercased_for_the_crate() {
        let out = std::env::temp_dir().to_string_lossy().into_owned();
        let args = run_args(&["a.mp3", "-l", " EN ", "--out", &out]).unwrap();
        let options = options_from(&args, &Default::default()).unwrap();
        assert_eq!(options.language, "en");
    }

    #[test]
    fn a_relative_destination_is_made_absolute_against_the_working_folder() {
        let args = run_args(&["a.mp3", "-l", "ru", "--out", "results"]).unwrap();
        let options = options_from(&args, &Default::default()).unwrap();
        let destination = options.destination.unwrap();
        assert!(destination.is_absolute());
        assert!(destination.ends_with("results"));
        assert_eq!(
            destination,
            std::env::current_dir().unwrap().join("results")
        );
    }

    #[test]
    fn the_tools_folder_is_the_flag_then_the_saved_setting() {
        let out = std::env::temp_dir().to_string_lossy().into_owned();
        let saved = homedeck_transcribe::TranscribeSettings {
            tools_dir: Some(PathBuf::from("/saved")),
            ..Default::default()
        };
        let with = |extra: &[&str], settings: &homedeck_transcribe::TranscribeSettings| {
            let mut args = vec!["a.mp3", "-l", "ru", "--out", &out];
            args.extend_from_slice(extra);
            options_from(&run_args(&args).unwrap(), settings)
                .unwrap()
                .tools_dir
        };
        assert_eq!(
            with(&["--tools", "/flag"], &saved),
            Some(PathBuf::from("/flag"))
        );
        assert_eq!(with(&[], &saved), Some(PathBuf::from("/saved")));
        assert_eq!(with(&[], &Default::default()), None);
    }

    #[test]
    fn flags_that_switch_things_off_reach_the_options() {
        let out = std::env::temp_dir().to_string_lossy().into_owned();
        let args = run_args(&[
            "a.mp3",
            "-l",
            "ru",
            "--out",
            &out,
            "--cpu",
            "--no-recursive",
            "--threads",
            "3",
            "--track",
            "2",
            "--model",
            "gigaam",
            "--hotwords",
            "terms.txt",
        ])
        .unwrap();
        let options = options_from(&args, &Default::default()).unwrap();
        assert_eq!(options.device, Device::Cpu);
        assert!(!options.recursive);
        assert_eq!(options.threads_per_job, Some(3));
        assert_eq!(options.track, 2);
        assert_eq!(options.model.as_deref(), Some("gigaam"));
        assert_eq!(options.hotwords_file, Some(PathBuf::from("terms.txt")));
    }

    #[test]
    fn speech_detection_is_standard_and_clean_up_off_unless_asked_for() {
        let out = std::env::temp_dir().to_string_lossy().into_owned();
        let args = run_args(&["a.mp3", "-l", "ru", "--out", &out]).unwrap();
        let options = options_from(&args, &Default::default()).unwrap();
        assert_eq!(options.speech_detection, SpeechDetection::Standard);
        assert!(!options.clean_audio);
        for (name, level) in [
            ("off", SpeechDetection::Off),
            ("sensitive", SpeechDetection::Sensitive),
            ("standard", SpeechDetection::Standard),
            ("strict", SpeechDetection::Strict),
        ] {
            let args = run_args(&[
                "a.mp3",
                "-l",
                "ru",
                "--out",
                &out,
                "--speech",
                name,
                "--clean-audio",
            ])
            .unwrap();
            let options = options_from(&args, &Default::default()).unwrap();
            assert_eq!(options.speech_detection, level, "{name}");
            assert!(options.clean_audio);
        }
        assert!(run_args(&["a.mp3", "-l", "ru", "--speech", "loud"]).is_err());
    }

    #[test]
    fn status_and_updates_take_an_optional_tools_folder() {
        match parse(&["status"]).unwrap() {
            TranscribeCommand::Status(args) => assert!(args.tools.is_none()),
            other => panic!("{other:?}"),
        }
        match parse(&["status", "--tools", "t"]).unwrap() {
            TranscribeCommand::Status(args) => assert_eq!(args.tools, Some(PathBuf::from("t"))),
            other => panic!("{other:?}"),
        }
        match parse(&["updates"]).unwrap() {
            TranscribeCommand::Updates(args) => assert!(!args.apply && args.tools.is_none()),
            other => panic!("{other:?}"),
        }
        match parse(&["updates", "--apply", "--tools", "t"]).unwrap() {
            TranscribeCommand::Updates(args) => {
                assert!(args.apply);
                assert_eq!(args.tools, Some(PathBuf::from("t")));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn rollback_needs_a_target() {
        assert_eq!(
            parse(&["rollback"]).unwrap_err().kind(),
            ErrorKind::MissingRequiredArgument
        );
        match parse(&["rollback", "engine-gpu", "--tools", "t"]).unwrap() {
            TranscribeCommand::Rollback(args) => {
                assert_eq!(args.target, "engine-gpu");
                assert_eq!(args.tools, Some(PathBuf::from("t")));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_unknown_subcommand_or_a_bare_transcribe_is_refused() {
        assert!(parse(&[]).is_err());
        assert!(parse(&["listen"]).is_err());
        assert!(parse(&["updates", "--apply=yes"]).is_err());
    }
}
