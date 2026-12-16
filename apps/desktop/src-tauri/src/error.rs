//! The one error type every `#[tauri::command]` rejects with.
//!
//! ## Why commands never return a bare string
//!
//! Tauri will happily serialize a `String` error, and the frontend would render it. But
//! a bare string has no shape, so every call site invents its own way to display it, and
//! nothing stops an error message from being built by `format!`-ing a value that came
//! out of a scanned file. This crate's whole purpose is keeping secrets out of places
//! they should not be, and an error surface is such a place — invariant I3 does not stop
//! at report files.
//!
//! [`CommandError`] therefore has a message, and its constructor routes it through the
//! same redaction the reports use. It may also carry a stable `code` (see [`code`]) naming
//! a refusal or a well-known failure: the frontend picks its own sentence by the code, in
//! the interface language, and shows the message only for a code it does not know or for
//! genuinely dynamic operating-system text. A process command's failure always carries a
//! code ([`ProcessCommandError`]), and its message goes the same way.

use homedeck_system::{ActionError, AutostartError};
use serde::Serialize;

/// A structured, already-redacted failure, matching `CommandError` in
/// `apps/desktop/ui/src/api/types/`.
#[derive(Debug, Clone, Serialize)]
pub struct CommandError {
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<&'static str>,
}

/// The stable ids of [`CommandError::code`]. The frontend's `lib/commandErrors.ts` has a
/// sentence for every one, in both languages; a test on each side keeps the two lists equal.
pub mod code {
    pub const NO_PROJECT: &str = "no_project";
    pub const CANNOT_OPEN_PROJECT: &str = "cannot_open_project";
    pub const NOT_A_FOLDER: &str = "not_a_folder";
    pub const NO_FOLDER: &str = "no_folder";
    pub const NOT_ABSOLUTE: &str = "not_absolute";
    pub const NO_DESTINATION: &str = "no_destination";
    pub const NO_OUTPUT_FILE: &str = "no_output_file";
    pub const OUTPUT_NOT_ABSOLUTE: &str = "output_not_absolute";
    pub const OUTPUT_IS_FOLDER: &str = "output_is_folder";
    pub const OUTPUT_NOT_A_FILE: &str = "output_not_a_file";
    pub const OUTPUT_PARENT_NOT_A_FOLDER: &str = "output_parent_not_a_folder";
    pub const INSIDE_SOURCE: &str = "inside_source";
    pub const NO_RESULT: &str = "no_result";
    pub const RESULT_MISSING: &str = "result_missing";
    pub const NOT_OUR_EXPORT: &str = "not_our_export";
    pub const PROFILE_MISSING: &str = "profile_missing";
    pub const REPORT_MISSING: &str = "report_missing";
    pub const OUTSIDE_BUNDLE: &str = "outside_bundle";
    pub const UNKNOWN_AGENT: &str = "unknown_agent";
    pub const NO_KEY: &str = "no_key";
    pub const NO_MODELS: &str = "no_models";
    pub const UNKNOWN_PRESET: &str = "unknown_preset";
    pub const UNKNOWN_PROFILE: &str = "unknown_profile";
    pub const INVALID_PORT: &str = "invalid_port";
    pub const NO_DEFAULT_FOLDER: &str = "no_default_folder";
    pub const NO_WINDOW: &str = "no_window";
    pub const CANCELLED: &str = "cancelled";
    pub const NOT_FOUND: &str = "not_found";
    pub const PERMISSION_DENIED: &str = "permission_denied";
    pub const NO_APP_DIRECTORIES: &str = "no_app_directories";
    pub const INVALID_JSON: &str = "invalid_json";
    pub const RUN_NOT_FOUND: &str = "run_not_found";
    pub const RUNS_DIFFERENT_PROJECTS: &str = "runs_different_projects";
    pub const RUN_WITHOUT_SNAPSHOT: &str = "run_without_snapshot";
    pub const SINGLE_FILE_TOO_LARGE: &str = "single_file_too_large";
    pub const STOPPED_UNEXPECTEDLY: &str = "stopped_unexpectedly";
    pub const ROOT_IS_LINK: &str = "root_is_link";
    pub const ADMINISTRATOR_DECLINED: &str = "administrator_declined";
    pub const NO_STORED_KEY: &str = "no_stored_key";
    pub const UNKNOWN_PROVIDER: &str = "unknown_provider";
    pub const AI_DISABLED: &str = "ai_disabled";
    pub const AI_CRITICAL_FINDINGS: &str = "ai_critical_findings";
    pub const AI_EMPTY_CONTEXT: &str = "ai_empty_context";
    pub const RAR_TOOL_MISSING: &str = "rar_tool_missing";
    pub const ARCHIVE_ENCRYPTED: &str = "archive_encrypted";
    pub const ARCHIVE_TOO_LARGE: &str = "archive_too_large";
    pub const ZERO_SPLIT_LIMIT: &str = "zero_split_limit";
    // Module "Transcription": the codes `homedeck-transcribe` and
    // `homedeck-transcribe-updates` refuse with, verbatim, and the module's own busy refusal.
    pub const NO_INPUTS: &str = "no_inputs";
    pub const BAD_LANGUAGE: &str = "bad_language";
    pub const UNKNOWN_MODEL: &str = "unknown_model";
    pub const MODEL_NO_LANGUAGE: &str = "model_no_language";
    pub const MODEL_INCOMPATIBLE: &str = "model_incompatible";
    pub const NO_MODEL_FOR_LANGUAGE: &str = "no_model_for_language";
    pub const MODEL_NOT_INSTALLED: &str = "model_not_installed";
    pub const ENGINE_MISSING: &str = "engine_missing";
    pub const FFMPEG_MISSING: &str = "ffmpeg_missing";
    pub const COMPANION_MISSING: &str = "companion_missing";
    pub const NON_ASCII_TOOLS: &str = "non_ascii_tools";
    pub const DESTINATION: &str = "destination";
    pub const BAD_PARALLEL: &str = "bad_parallel";
    pub const HOTWORDS_MISSING: &str = "hotwords_missing";
    pub const IO: &str = "io";
    pub const HOST_NOT_ALLOWED: &str = "host_not_allowed";
    pub const NETWORK: &str = "network";
    pub const HTTP_STATUS: &str = "http_status";
    pub const BAD_METADATA: &str = "bad_metadata";
    pub const CHECKSUM_MISMATCH: &str = "checksum_mismatch";
    pub const NO_CHECKSUM: &str = "no_checksum";
    pub const NO_ASSET: &str = "no_asset";
    pub const EXTRACT_FAILED: &str = "extract_failed";
    pub const SMOKE_TEST_FAILED: &str = "smoke_test_failed";
    pub const NOTHING_TO_ROLL_BACK: &str = "nothing_to_roll_back";
    pub const NOT_IN_CHECK: &str = "not_in_check";
    pub const TRANSCRIBE_BUSY: &str = "transcribe_busy";
    // Module "Assistant" (Q69, stage T3).
    pub const ASSISTANT_BUSY: &str = "assistant_busy";
    pub const ASSISTANT_NO_PROFILE: &str = "assistant_no_profile";
    pub const ASSISTANT_BAD_PROFILE: &str = "assistant_bad_profile";
    pub const ASSISTANT_TOO_LONG: &str = "assistant_too_long";
    pub const ASSISTANT_TIMEOUT: &str = "assistant_timeout";
    pub const ASSISTANT_NO_CONVERSATION: &str = "assistant_no_conversation";
    pub const ASSISTANT_KEY_REJECTED: &str = "assistant_key_rejected";
    pub const ASSISTANT_MODEL_NOT_FOUND: &str = "assistant_model_not_found";
    pub const ASSISTANT_RATE_LIMITED: &str = "assistant_rate_limited";
    pub const ASSISTANT_UNREACHABLE: &str = "assistant_unreachable";
    pub const ASSISTANT_INVALID: &str = "assistant_invalid";
    // Module "Telegram" (Q69): the archive, its index and its search.
    pub const ARCHIVE_LOCKED: &str = "archive_locked";
    pub const NOT_AN_ARCHIVE: &str = "not_an_archive";
    pub const UNKNOWN_CHAT: &str = "unknown_chat";
    pub const TELEGRAM_SETTINGS_UNREADABLE: &str = "telegram_settings_unreadable";
    pub const INDEX_UNAVAILABLE: &str = "index_unavailable";
    pub const QUERY_INVALID: &str = "query_invalid";
    pub const PERIOD_UNRECOGNIZED: &str = "period_unrecognized";
    pub const BAD_TELEGRAM_LINK: &str = "bad_telegram_link";
    // Module "Telegram": the collector itself (Q69, stage T5).
    pub const COLLECTOR_RUNNING: &str = "collector_running";
    pub const COLLECTOR_NOT_RUNNING: &str = "collector_not_running";
    pub const TELEGRAM_DISABLED: &str = "telegram_disabled";
    pub const TELEGRAM_NOT_CONFIGURED: &str = "telegram_not_configured";
    pub const TELEGRAM_CREDENTIALS: &str = "telegram_credentials";
    pub const TELEGRAM_SETTINGS_INVALID: &str = "telegram_settings_invalid";
    pub const TELEGRAM_CHATIMPORT_RUNNING: &str = "telegram_chatimport_running";
    // The knowledge base (stage T4): notes, saved queries and packs.
    pub const KNOWLEDGE_INVALID: &str = "knowledge_invalid";
    pub const PACK_REFUSED: &str = "pack_refused";
    pub const PACK_EXISTS: &str = "pack_exists";
    pub const NO_SUCH_PACK: &str = "no_such_pack";

    /// Every code, for the test that pins the list the frontend mirrors.
    pub const ALL: &[&str] = &[
        NO_PROJECT,
        CANNOT_OPEN_PROJECT,
        NOT_A_FOLDER,
        NO_FOLDER,
        NOT_ABSOLUTE,
        NO_DESTINATION,
        NO_OUTPUT_FILE,
        OUTPUT_NOT_ABSOLUTE,
        OUTPUT_IS_FOLDER,
        OUTPUT_NOT_A_FILE,
        OUTPUT_PARENT_NOT_A_FOLDER,
        INSIDE_SOURCE,
        NO_RESULT,
        RESULT_MISSING,
        NOT_OUR_EXPORT,
        PROFILE_MISSING,
        REPORT_MISSING,
        OUTSIDE_BUNDLE,
        UNKNOWN_AGENT,
        NO_KEY,
        NO_MODELS,
        UNKNOWN_PRESET,
        UNKNOWN_PROFILE,
        INVALID_PORT,
        NO_DEFAULT_FOLDER,
        NO_WINDOW,
        CANCELLED,
        NOT_FOUND,
        PERMISSION_DENIED,
        NO_APP_DIRECTORIES,
        INVALID_JSON,
        RUN_NOT_FOUND,
        RUNS_DIFFERENT_PROJECTS,
        RUN_WITHOUT_SNAPSHOT,
        SINGLE_FILE_TOO_LARGE,
        STOPPED_UNEXPECTEDLY,
        ROOT_IS_LINK,
        ADMINISTRATOR_DECLINED,
        NO_STORED_KEY,
        UNKNOWN_PROVIDER,
        AI_DISABLED,
        AI_CRITICAL_FINDINGS,
        AI_EMPTY_CONTEXT,
        RAR_TOOL_MISSING,
        ARCHIVE_ENCRYPTED,
        ARCHIVE_TOO_LARGE,
        ZERO_SPLIT_LIMIT,
        NO_INPUTS,
        BAD_LANGUAGE,
        UNKNOWN_MODEL,
        MODEL_NO_LANGUAGE,
        MODEL_INCOMPATIBLE,
        NO_MODEL_FOR_LANGUAGE,
        MODEL_NOT_INSTALLED,
        ENGINE_MISSING,
        FFMPEG_MISSING,
        COMPANION_MISSING,
        NON_ASCII_TOOLS,
        DESTINATION,
        BAD_PARALLEL,
        HOTWORDS_MISSING,
        IO,
        HOST_NOT_ALLOWED,
        NETWORK,
        HTTP_STATUS,
        BAD_METADATA,
        CHECKSUM_MISMATCH,
        NO_CHECKSUM,
        NO_ASSET,
        EXTRACT_FAILED,
        SMOKE_TEST_FAILED,
        NOTHING_TO_ROLL_BACK,
        NOT_IN_CHECK,
        TRANSCRIBE_BUSY,
        ARCHIVE_LOCKED,
        NOT_AN_ARCHIVE,
        UNKNOWN_CHAT,
        TELEGRAM_SETTINGS_UNREADABLE,
        INDEX_UNAVAILABLE,
        QUERY_INVALID,
        PERIOD_UNRECOGNIZED,
        BAD_TELEGRAM_LINK,
        COLLECTOR_RUNNING,
        COLLECTOR_NOT_RUNNING,
        TELEGRAM_DISABLED,
        TELEGRAM_NOT_CONFIGURED,
        TELEGRAM_CREDENTIALS,
        TELEGRAM_SETTINGS_INVALID,
        TELEGRAM_CHATIMPORT_RUNNING,
        KNOWLEDGE_INVALID,
        PACK_REFUSED,
        PACK_EXISTS,
        NO_SUCH_PACK,
        ASSISTANT_BUSY,
        ASSISTANT_NO_PROFILE,
        ASSISTANT_BAD_PROFILE,
        ASSISTANT_TOO_LONG,
        ASSISTANT_TIMEOUT,
        ASSISTANT_NO_CONVERSATION,
        ASSISTANT_KEY_REJECTED,
        ASSISTANT_MODEL_NOT_FOUND,
        ASSISTANT_RATE_LIMITED,
        ASSISTANT_UNREACHABLE,
        ASSISTANT_INVALID,
    ];
}

/// The code an I/O failure earns by its kind; any other kind stays uncoded, its message
/// being the operating system's own text.
pub fn io_code(error: &std::io::Error) -> Option<&'static str> {
    match error.kind() {
        std::io::ErrorKind::NotFound => Some(code::NOT_FOUND),
        std::io::ErrorKind::PermissionDenied => Some(code::PERMISSION_DENIED),
        _ => None,
    }
}

impl CommandError {
    /// Builds an error from anything displayable, redacting it on the way through.
    ///
    /// The redaction is not decoration. An I/O error names the path it failed on, and a
    /// path can be `…/config/.env`; a parse error can quote the line it choked on. Both
    /// reach the user's screen, and a screenshot of a crash is one of the most commonly
    /// shared artifacts there is.
    pub fn new(message: impl std::fmt::Display) -> Self {
        Self {
            message: homedeck_security::patterns::keyword::redacted_line(&message.to_string()),
            code: None,
        }
    }

    /// Like [`CommandError::new`], naming the refusal by a stable [`code`].
    pub fn coded(code: &'static str, message: impl std::fmt::Display) -> Self {
        Self {
            code: Some(code),
            ..Self::new(message)
        }
    }

    pub(crate) fn with_code(mut self, code: Option<&'static str>) -> Self {
        self.code = code;
        self
    }
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CommandError {}

/// Every fallible command returns this, the process commands excepted.
pub type CommandResult<T> = std::result::Result<T, CommandError>;

/// The code of a failure that has no more specific one.
pub const OS_ERROR_CODE: &str = "os";

/// Why a process or autostart command failed: `code` is what the frontend picks its
/// sentence by.
///
/// The codes are [`ActionError::code`]'s and [`AutostartError::code`]'s, plus the two refusals the shell adds itself
/// ([`crate::commands::process::ALREADY_SUSPENDED`] and
/// [`crate::commands::process::NOT_SUSPENDED`]).
#[derive(Debug, Clone, Serialize)]
pub struct ProcessCommandError {
    pub code: String,
    pub message: String,
}

impl ProcessCommandError {
    pub fn new(code: &str, message: impl std::fmt::Display) -> Self {
        Self {
            code: code.to_string(),
            message: CommandError::new(message).message,
        }
    }
}

impl std::fmt::Display for ProcessCommandError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ProcessCommandError {}

impl From<ActionError> for ProcessCommandError {
    fn from(error: ActionError) -> Self {
        Self::new(error.code(), error)
    }
}

impl From<AutostartError> for ProcessCommandError {
    fn from(error: AutostartError) -> Self {
        Self::new(error.code(), error)
    }
}

impl From<tauri::Error> for ProcessCommandError {
    fn from(error: tauri::Error) -> Self {
        Self::new(OS_ERROR_CODE, error)
    }
}

macro_rules! from_error {
    ($($source:ty),+ $(,)?) => {
        $(
            impl From<$source> for CommandError {
                fn from(error: $source) -> Self {
                    Self::new(error)
                }
            }
        )+
    };
}

from_error!(
    homedeck_security::SecurityError,
    homedeck_storage::StorageError,
    homedeck_system::SystemError,
    serde_json::Error,
    tauri::Error,
);

impl From<std::io::Error> for CommandError {
    fn from(error: std::io::Error) -> Self {
        let code = io_code(&error);
        Self::new(error).with_code(code)
    }
}

impl From<homedeck_core::CoreError> for CommandError {
    fn from(error: homedeck_core::CoreError) -> Self {
        use homedeck_core::CoreError;
        let code = match &error {
            CoreError::Read { source, .. } | CoreError::Write { source, .. } => io_code(source),
            CoreError::NoAppDirectories => Some(code::NO_APP_DIRECTORIES),
            CoreError::InvalidJson { .. } => Some(code::INVALID_JSON),
        };
        Self::new(error).with_code(code)
    }
}

impl From<homedeck_scanner::ScannerError> for CommandError {
    fn from(error: homedeck_scanner::ScannerError) -> Self {
        let code = match &error {
            homedeck_scanner::ScannerError::Cancelled => Some(code::CANCELLED),
            _ => None,
        };
        Self::new(error).with_code(code)
    }
}

impl From<homedeck_engine::EngineError> for CommandError {
    fn from(error: homedeck_engine::EngineError) -> Self {
        use homedeck_engine::EngineError;
        let code = match &error {
            EngineError::OutputInsideSource { .. } => Some(code::INSIDE_SOURCE),
            EngineError::SingleFileTooLarge { .. } => Some(code::SINGLE_FILE_TOO_LARGE),
            EngineError::RunNotFound { .. } => Some(code::RUN_NOT_FOUND),
            EngineError::RunsFromDifferentProjects { .. } => Some(code::RUNS_DIFFERENT_PROJECTS),
            EngineError::RunWithoutSnapshot { .. } => Some(code::RUN_WITHOUT_SNAPSHOT),
            EngineError::Cancelled
            | EngineError::Scanner(homedeck_scanner::ScannerError::Cancelled)
            | EngineError::Security(homedeck_security::SecurityError::Cancelled) => {
                Some(code::CANCELLED)
            }
            EngineError::Io { source, .. } => io_code(source),
            EngineError::Archive(archive) => archive_code(archive),
            EngineError::ZeroSplitLimit => Some(code::ZERO_SPLIT_LIMIT),
            _ => None,
        };
        Self::new(error).with_code(code)
    }
}

fn archive_code(error: &homedeck_archive::ArchiveError) -> Option<&'static str> {
    use homedeck_archive::ArchiveError;
    match error {
        ArchiveError::Read { source, .. } | ArchiveError::Write { source, .. } => io_code(source),
        ArchiveError::RarToolMissing => Some(code::RAR_TOOL_MISSING),
        ArchiveError::Encrypted { .. } => Some(code::ARCHIVE_ENCRYPTED),
        ArchiveError::ExtractionTooLarge { .. } => Some(code::ARCHIVE_TOO_LARGE),
        ArchiveError::Cancelled => Some(code::CANCELLED),
        _ => None,
    }
}

impl From<homedeck_archive::ArchiveError> for CommandError {
    fn from(error: homedeck_archive::ArchiveError) -> Self {
        let code = archive_code(&error);
        Self::new(error).with_code(code)
    }
}

impl From<homedeck_sanitize::SanitizeError> for CommandError {
    fn from(error: homedeck_sanitize::SanitizeError) -> Self {
        use homedeck_sanitize::SanitizeError;
        let code = match &error {
            SanitizeError::DestinationInsideSource { .. }
            | SanitizeError::ArchiveInsideSource { .. } => Some(code::INSIDE_SOURCE),
            SanitizeError::SourceNotADirectory { .. } => Some(code::NOT_A_FOLDER),
            SanitizeError::Read { source, .. } | SanitizeError::Write { source, .. } => {
                io_code(source)
            }
            SanitizeError::Archive { source, .. } => archive_code(source),
            SanitizeError::Scanner(homedeck_scanner::ScannerError::Cancelled)
            | SanitizeError::Cancelled => Some(code::CANCELLED),
            _ => None,
        };
        Self::new(error).with_code(code)
    }
}

impl From<homedeck_disk::DiskError> for CommandError {
    fn from(error: homedeck_disk::DiskError) -> Self {
        use homedeck_disk::DiskError;
        let code = match &error {
            DiskError::Cancelled => Some(code::CANCELLED),
            DiskError::Root { source, .. } => io_code(source),
            DiskError::NotADirectory { .. } => Some(code::NOT_A_FOLDER),
            DiskError::RootIsLink { .. } => Some(code::ROOT_IS_LINK),
        };
        Self::new(error).with_code(code)
    }
}

/// The crate's codes are the strings in [`code`] (a test holds the two lists together), so
/// the frontend translates them like any other.
impl From<homedeck_transcribe::TranscribeError> for CommandError {
    fn from(error: homedeck_transcribe::TranscribeError) -> Self {
        Self::coded(error.code(), &error)
    }
}

impl From<homedeck_transcribe_updates::UpdateError> for CommandError {
    fn from(error: homedeck_transcribe_updates::UpdateError) -> Self {
        Self::coded(error.code(), &error)
    }
}

impl From<homedeck_inventory::InventoryError> for CommandError {
    fn from(error: homedeck_inventory::InventoryError) -> Self {
        use homedeck_inventory::InventoryError;
        let code = match &error {
            InventoryError::NoDestination => Some(code::NO_DEFAULT_FOLDER),
            InventoryError::Write { source, .. } => io_code(source),
            InventoryError::AdministratorDeclined => Some(code::ADMINISTRATOR_DECLINED),
            _ => None,
        };
        Self::new(error).with_code(code)
    }
}

impl From<homedeck_ai::AiError> for CommandError {
    fn from(error: homedeck_ai::AiError) -> Self {
        use homedeck_ai::{AiError, Refusal};
        let code = match &error {
            AiError::NoKey { .. } => Some(code::NO_STORED_KEY),
            AiError::UnknownProvider { .. } => Some(code::UNKNOWN_PROVIDER),
            AiError::Refused(Refusal::CriticalFindings { .. }) => Some(code::AI_CRITICAL_FINDINGS),
            AiError::Refused(Refusal::Disabled) => Some(code::AI_DISABLED),
            AiError::Refused(Refusal::EmptyContext) => Some(code::AI_EMPTY_CONTEXT),
            AiError::Bundle { source, .. } => io_code(source),
            _ => None,
        };
        Self::new(error).with_code(code)
    }
}

impl From<homedeck_telegram::TelegramError> for CommandError {
    fn from(error: homedeck_telegram::TelegramError) -> Self {
        use homedeck_telegram::TelegramError as T;
        let mapped = match &error {
            T::Disabled => Some(code::TELEGRAM_DISABLED),
            T::NotConfigured => Some(code::TELEGRAM_NOT_CONFIGURED),
            T::ArchiveBusy => Some(code::ARCHIVE_LOCKED),
            T::ChatImportRunning => Some(code::TELEGRAM_CHATIMPORT_RUNNING),
            T::CredentialStore { .. } => Some(code::TELEGRAM_CREDENTIALS),
            T::InvalidSettings(_) => Some(code::TELEGRAM_SETTINGS_INVALID),
            _ => None,
        };
        Self::new(error).with_code(mapped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_in_an_error_message_is_redacted_before_it_can_reach_the_screen() {
        // The realistic shape: an I/O failure that names the file, where the "file" is a
        // value someone pasted into a config. A crash screenshot is a shared artifact.
        let error = CommandError::new("failed to read API_KEY=sk-super-secret-value-here");
        assert!(
            !error.message.contains("sk-super-secret-value-here"),
            "secret survived into the error surface: {}",
            error.message
        );
        assert!(error.message.contains("<REDACTED>"));
    }

    #[test]
    fn an_ordinary_error_message_survives_intact() {
        // Over-redaction would make errors useless, so the common case must pass through.
        let error = CommandError::new("project directory does not exist");
        assert_eq!(error.message, "project directory does not exist");
    }

    #[test]
    fn the_serialized_shape_is_the_one_the_frontend_declares() {
        let json = serde_json::to_value(CommandError::new("boom")).unwrap();
        assert_eq!(json["message"], "boom");
        assert_eq!(json.as_object().unwrap().len(), 1);

        let coded = serde_json::to_value(CommandError::coded(code::NO_PROJECT, "boom")).unwrap();
        assert_eq!(coded["code"], "no_project");
        assert_eq!(coded["message"], "boom");
        assert_eq!(coded.as_object().unwrap().len(), 2);
    }

    #[test]
    fn every_code_is_snake_case_and_listed_once() {
        let mut seen = std::collections::HashSet::new();
        for id in code::ALL {
            assert!(
                !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{id}"
            );
            assert!(seen.insert(*id), "{id} listed twice");
        }
    }

    #[test]
    fn io_errors_earn_a_code_by_kind_and_unknown_kinds_stay_uncoded() {
        let denied: CommandError =
            std::io::Error::from(std::io::ErrorKind::PermissionDenied).into();
        assert_eq!(denied.code, Some("permission_denied"));
        let missing: CommandError = std::io::Error::from(std::io::ErrorKind::NotFound).into();
        assert_eq!(missing.code, Some("not_found"));
        let other: CommandError = std::io::Error::other("disk on fire").into();
        assert_eq!(other.code, None);
    }

    #[test]
    fn engine_refusals_carry_their_codes() {
        use homedeck_engine::EngineError;
        let cases: Vec<(EngineError, &str)> = vec![
            (
                EngineError::OutputInsideSource {
                    source_root: "a".into(),
                    output_root: "a/b".into(),
                },
                "inside_source",
            ),
            (EngineError::Cancelled, "cancelled"),
            (EngineError::RunNotFound { run_id: 3 }, "run_not_found"),
            (
                EngineError::RunsFromDifferentProjects {
                    base_run_id: 1,
                    target_run_id: 2,
                },
                "runs_different_projects",
            ),
            (
                EngineError::RunWithoutSnapshot { run_id: 4 },
                "run_without_snapshot",
            ),
            (
                EngineError::SingleFileTooLarge { limit: 5 },
                "single_file_too_large",
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(CommandError::from(error).code, Some(expected));
        }
    }

    #[test]
    fn core_errors_carry_their_codes() {
        use homedeck_core::CoreError;
        assert_eq!(
            CommandError::from(CoreError::NoAppDirectories).code,
            Some("no_app_directories")
        );
        let read = CoreError::Read {
            path: "x".into(),
            source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        };
        assert_eq!(CommandError::from(read).code, Some("permission_denied"));
    }

    #[test]
    fn run_failures_of_the_other_crates_carry_their_codes() {
        use homedeck_ai::{AiError, Refusal};
        use homedeck_archive::ArchiveError;
        use homedeck_disk::DiskError;
        use homedeck_inventory::InventoryError;
        use homedeck_sanitize::SanitizeError;

        let codes = [
            (CommandError::from(DiskError::Cancelled).code, "cancelled"),
            (
                CommandError::from(DiskError::NotADirectory { path: "x".into() }).code,
                "not_a_folder",
            ),
            (
                CommandError::from(DiskError::RootIsLink { path: "x".into() }).code,
                "root_is_link",
            ),
            (
                CommandError::from(InventoryError::NoDestination).code,
                "no_default_folder",
            ),
            (
                CommandError::from(InventoryError::AdministratorDeclined).code,
                "administrator_declined",
            ),
            (
                CommandError::from(AiError::Refused(Refusal::Disabled)).code,
                "ai_disabled",
            ),
            (
                CommandError::from(AiError::Refused(Refusal::EmptyContext)).code,
                "ai_empty_context",
            ),
            (
                CommandError::from(AiError::Refused(Refusal::CriticalFindings { count: 2 })).code,
                "ai_critical_findings",
            ),
            (
                CommandError::from(AiError::UnknownProvider {
                    provider: "x".into(),
                })
                .code,
                "unknown_provider",
            ),
            (
                CommandError::from(AiError::NoKey {
                    provider: "x".into(),
                })
                .code,
                "no_stored_key",
            ),
            (
                CommandError::from(ArchiveError::RarToolMissing).code,
                "rar_tool_missing",
            ),
            (
                CommandError::from(homedeck_engine::EngineError::Archive(
                    ArchiveError::Encrypted {
                        archive: "a.zip".into(),
                    },
                ))
                .code,
                "archive_encrypted",
            ),
            (
                CommandError::from(homedeck_engine::EngineError::ZeroSplitLimit).code,
                "zero_split_limit",
            ),
            (
                CommandError::from(SanitizeError::SourceNotADirectory { path: "x".into() }).code,
                "not_a_folder",
            ),
            (
                CommandError::from(SanitizeError::Cancelled).code,
                "cancelled",
            ),
        ];
        for (actual, expected) in codes {
            assert_eq!(actual, Some(expected));
            assert!(code::ALL.contains(&expected), "{expected} is not listed");
        }
    }

    #[test]
    fn each_transcription_error_maps_to_its_own_stable_code() {
        use homedeck_transcribe::TranscribeError as T;
        let path = std::path::PathBuf::from("x");
        let cases: Vec<(T, &str)> = vec![
            (T::NoInputs, "no_inputs"),
            (T::BadLanguage("x".into()), "bad_language"),
            (T::UnknownModel("x".into()), "unknown_model"),
            (
                T::ModelNoLanguage {
                    model: "m".into(),
                    language: "xx".into(),
                },
                "model_no_language",
            ),
            (T::NoModelForLanguage("xx".into()), "no_model_for_language"),
            (
                T::ModelIncompatible {
                    model: "m".into(),
                    reason: "r".into(),
                },
                "model_incompatible",
            ),
            (T::ModelNotInstalled(path.clone()), "model_not_installed"),
            (T::EngineMissing(path.clone()), "engine_missing"),
            (T::FfmpegMissing("ffmpeg"), "ffmpeg_missing"),
            (T::CompanionMissing(path.clone()), "companion_missing"),
            (T::NonAsciiTools(path.clone()), "non_ascii_tools"),
            (T::NoDestination, "no_destination"),
            (
                T::Destination {
                    path: path.clone(),
                    reason: "r".into(),
                },
                "destination",
            ),
            (T::BadParallel { got: 0, max: 10 }, "bad_parallel"),
            (T::HotwordsMissing(path), "hotwords_missing"),
            (T::Cancelled, "cancelled"),
            (
                T::Io {
                    context: "c".into(),
                    source: std::io::ErrorKind::Other.into(),
                },
                "io",
            ),
        ];
        for (error, expected) in cases {
            let message = error.to_string();
            let mapped = CommandError::from(error);
            assert_eq!(mapped.code, Some(expected));
            assert!(code::ALL.contains(&expected), "{expected} is not listed");
            assert!(!message.is_empty());
            assert!(!mapped.message.is_empty());
        }
    }

    #[test]
    fn each_update_error_maps_to_its_own_stable_code() {
        use homedeck_transcribe_updates::UpdateError as U;
        let cases: Vec<(U, &str)> = vec![
            (U::HostNotAllowed { url: "u".into() }, "host_not_allowed"),
            (
                U::Network {
                    url: "u".into(),
                    reason: "r".into(),
                },
                "network",
            ),
            (
                U::HttpStatus {
                    url: "u".into(),
                    status: 404,
                },
                "http_status",
            ),
            (
                U::BadMetadata {
                    source_name: "s".into(),
                    reason: "r".into(),
                },
                "bad_metadata",
            ),
            (
                U::ChecksumMismatch {
                    item: "i".into(),
                    expected: "e".into(),
                    actual: "a".into(),
                },
                "checksum_mismatch",
            ),
            (U::NoChecksum { item: "i".into() }, "no_checksum"),
            (
                U::NoAsset {
                    asset: "a".into(),
                    version: "v".into(),
                },
                "no_asset",
            ),
            (
                U::Extract {
                    item: "i".into(),
                    reason: "r".into(),
                },
                "extract_failed",
            ),
            (
                U::SmokeTest {
                    version: "v".into(),
                    reason: "r".into(),
                },
                "smoke_test_failed",
            ),
            (
                U::NothingToRollBack { item: "i".into() },
                "nothing_to_roll_back",
            ),
            (U::NotInCheck { item: "i".into() }, "not_in_check"),
            (U::Cancelled, "cancelled"),
            (
                U::Io {
                    context: "c".into(),
                    source: std::io::ErrorKind::Other.into(),
                },
                "io",
            ),
        ];
        for (error, expected) in cases {
            let mapped = CommandError::from(error);
            assert_eq!(mapped.code, Some(expected));
            assert!(code::ALL.contains(&expected), "{expected} is not listed");
        }
    }

    #[test]
    fn the_module_codes_are_constants_the_commands_can_name() {
        assert_eq!(code::TRANSCRIBE_BUSY, "transcribe_busy");
        assert_eq!(code::NOT_IN_CHECK, "not_in_check");
        assert_eq!(code::STOPPED_UNEXPECTEDLY, "stopped_unexpectedly");
        assert_eq!(code::NOT_ABSOLUTE, "not_absolute");
        assert_eq!(code::NO_DEFAULT_FOLDER, "no_default_folder");
        for listed in [
            code::TRANSCRIBE_BUSY,
            code::STOPPED_UNEXPECTEDLY,
            code::NOT_ABSOLUTE,
        ] {
            assert!(code::ALL.contains(&listed), "{listed}");
        }
    }

    #[test]
    fn a_transcription_error_message_is_redacted_on_its_way_out() {
        let error = homedeck_transcribe::TranscribeError::BadLanguage(
            "API_KEY=sk-super-secret-value-here".into(),
        );
        let mapped = CommandError::from(error);
        assert!(!mapped.message.contains("sk-super-secret-value-here"));
        assert_eq!(mapped.code, Some("bad_language"));
    }

    #[test]
    fn an_error_without_a_known_code_stays_uncoded() {
        let error = CommandError::from(homedeck_inventory::InventoryError::UnknownSection(
            "x".into(),
        ));
        assert_eq!(error.code, None);
    }

    #[test]
    fn a_process_failure_carries_the_contract_code_and_message_only() {
        let error = ProcessCommandError::from(ActionError::IdentityChanged { pid: 41 });
        let json = serde_json::to_value(&error).unwrap();
        assert_eq!(json["code"], "identity_changed");
        assert_eq!(json["message"], "pid 41 now belongs to a different process");
        assert_eq!(json.as_object().unwrap().len(), 2);
    }

    #[test]
    fn an_elevated_refusal_reaches_the_frontend_with_its_code_and_reason() {
        let error = ProcessCommandError::from(ActionError::Elevated);
        assert_eq!(error.code, "elevated");
        assert_eq!(
            error.message,
            "homedeck is running as administrator; process actions are off"
        );
    }

    #[test]
    fn a_process_failure_message_is_redacted_too() {
        let error = ProcessCommandError::new(OS_ERROR_CODE, "TOKEN=abc123-not-for-the-screen");
        assert!(!error.message.contains("abc123-not-for-the-screen"));
    }

    #[test]
    fn io_errors_convert_and_are_redacted_on_the_way() {
        let io = std::io::Error::other("open failed for PASSWORD=hunter2placeholder");
        let error: CommandError = io.into();
        assert!(!error.message.contains("hunter2placeholder"));
    }

    #[test]
    fn collector_refusals_carry_their_codes() {
        use homedeck_telegram::TelegramError as T;
        let cases: Vec<(T, &str)> = vec![
            (T::Disabled, "telegram_disabled"),
            (T::NotConfigured, "telegram_not_configured"),
            (T::ArchiveBusy, "archive_locked"),
            (T::ChatImportRunning, "telegram_chatimport_running"),
            (
                T::CredentialStore {
                    message: "store is locked".to_string(),
                },
                "telegram_credentials",
            ),
            (
                T::InvalidSettings("disk.high_watermark_gb must exceed low_watermark_gb".into()),
                "telegram_settings_invalid",
            ),
        ];
        for (error, expected) in cases {
            let mapped = CommandError::from(error);
            assert_eq!(mapped.code, Some(expected));
            assert!(code::ALL.contains(&expected), "{expected} is not listed");
        }
    }
}
