//! The serialized shapes the commands return.
//!
//! Each struct here has a hand-written counterpart under
//! `apps/desktop/ui/src/api/types/`. There is no code generation between them: the
//! surface is small, and the alternative — a build-time schema exporter — is a
//! dependency and a build step to maintain for a boundary that changes rarely. The
//! field names are `serde`'s defaults (snake_case), so both sides read identically and
//! nothing renames anything in between.
//!
//! Those declarations are the contract. When these change, they change with them.

use homedeck_disk::DiskReport;
use homedeck_engine::single_file::SingleFilePlanFile;
use homedeck_system::{PortInfo, ProcessSample};
use serde::{Deserialize, Serialize};

// --- Local AI handoff (stage S13, offline path) -----------------------------------

/// A coding agent this build can address a handoff to.
#[derive(Debug, Clone, Serialize)]
pub struct LocalAgentInfo {
    pub id: String,
    pub display_name: String,
    /// The command to run inside the bundle directory.
    pub command: String,
}

/// What a prepared handoff left behind, and what to do with it.
#[derive(Debug, Clone, Serialize)]
pub struct HandoffResult {
    /// The file that was written.
    pub path: String,
    /// Where to start the agent.
    pub working_dir: String,
    /// The command to run there.
    pub command: String,
    pub agent_name: String,
}

// --- AI API path (stage S13, network path) ----------------------------------------

/// What the settings screen needs to decide what to offer.
///
/// Carries no key and no way to obtain one: `key_stored` comes from
/// `homedeck_ai_api::keys::has_key`, which answers the question without reading the
/// secret, so a stored key never crosses the IPC boundary outbound.
#[derive(Debug, Clone, Serialize)]
pub struct AiApiStatus {
    pub provider: String,
    pub provider_display_name: String,
    /// Whether the integration is switched on in settings.
    pub enabled: bool,
    /// Whether a key is in this machine's credential store.
    pub key_stored: bool,
    /// Models this build knows about, most capable first. Advisory — a model released
    /// later still works, because the field is a free-form string.
    pub known_models: Vec<AiModelInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiModelInfo {
    pub id: String,
    pub display_name: String,
    pub context_tokens: u64,
}

/// What sending would mean, for the confirmation step.
#[derive(Debug, Clone, Serialize)]
pub struct AiSendPlan {
    pub provider: String,
    pub model: String,
    pub context_files: usize,
    pub context_bytes: u64,
    /// Bytes as people read them. Formatted here rather than in the frontend so the
    /// window and the CLI cannot disagree about what 1.5 MB means (invariant I4).
    pub context_bytes_display: String,
    pub estimated_tokens: u64,
    /// `null` means the bundle carries no scan — **not** that it is clean. The screen
    /// renders that as "not verified"; collapsing it into `0` would be this product
    /// stating something false about somebody's secrets.
    pub critical_findings: Option<u64>,
    /// True when the estimate alone exceeds the model's advertised window.
    pub exceeds_context: bool,
    /// Whether anything blocks the send right now, and what.
    pub refusal: Option<String>,
    /// True when the only thing blocking it is the critical-findings guard, which the
    /// user may override explicitly. Kept separate from `refusal` so the screen knows
    /// whether to offer an override at all — a switched-off integration is not
    /// overridable from this screen.
    pub overridable: bool,
}

/// The answer, once it has come back.
#[derive(Debug, Clone, Serialize)]
pub struct AiAnswerResult {
    pub text: String,
    pub model: String,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub stopped_early: Option<String>,
    /// Where the answer was appended inside the bundle.
    pub answer_file: String,
}

/// One send, finished or failed. The only event this path emits.
#[derive(Debug, Clone, Serialize)]
pub struct AiFinishedEvent {
    pub run_id: String,
    pub answer: Option<AiAnswerResult>,
    /// Already redacted, like every other error that reaches this window.
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
}

// --- Application metadata ---------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct PresetInfo {
    pub name: String,
    pub description: String,
    pub export_profile: String,
    pub safe_mode: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfileInfo {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppInfo {
    pub version: String,
    pub presets: Vec<PresetInfo>,
    pub profiles: Vec<ProfileInfo>,
    pub project_config_file_name: String,
    /// A fixed, human-readable statement of invariant I1, shown in the UI. Sent from the
    /// backend rather than hardcoded in the frontend so it states what the *binary*
    /// does, not what the page author believed it did.
    pub network_access: String,
}

// --- Project resolution -----------------------------------------------------------

/// Where each part of the resolved configuration came from, so a user can tell why an
/// export is about to run in `safe` mode. Mirrors the CLI's own `ResolutionTrace`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ResolutionTrace {
    pub project_config: Option<String>,
    pub preset: Option<String>,
    pub profile: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectContext {
    pub root: String,
    pub config: homedeck_core::config::Config,
    pub resolution: ResolutionTrace,
}

// --- Preview ----------------------------------------------------------------------

/// One node of the preview tree.
///
/// Directories are synthetic: the export plan is a flat list of files, and the tree is
/// assembled from their paths. A directory's status is aggregated from its descendants
/// so a collapsed folder still shows that something inside it needs attention.
#[derive(Debug, Clone, Serialize)]
pub struct TreeNode {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub status: String,
    pub reason: Option<String>,
    pub severity: Option<String>,
    pub size: Option<u64>,
    pub children: Option<Vec<TreeNode>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewReport {
    pub project: String,
    pub profile: String,
    pub safe_mode: String,
    pub diff_mode: String,
    pub included_files: usize,
    pub excluded_files: usize,
    pub skipped_dirs: usize,
    pub estimated_bytes: u64,
    pub estimated_tokens: u64,
    pub dropped_by_budget: usize,
    pub sensitive_count: usize,
    pub tree: TreeNode,
}

// --- Security scan ----------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub kind: String,
    pub severity: String,
    pub confidence: String,
    pub file: String,
    pub line: Option<usize>,
    pub rule: String,
    /// Already redacted by `homedeck-security` before it reaches this struct
    /// (invariant I3) — nothing here re-derives or "improves" it.
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanSummary {
    pub sensitive_files: usize,
    pub potential_secrets: usize,
    pub risky_code: usize,
    pub total_findings: usize,
    /// Findings at `critical` severity. Surfaced separately because it is the single
    /// number that should stop someone from sharing a bundle.
    pub critical: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanReport {
    pub project: String,
    pub safe_mode: String,
    pub scanned_files: usize,
    pub summary: ScanSummary,
    pub findings: Vec<Finding>,
}

// --- Export -----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ExportReport {
    pub run_id: i64,
    pub project: String,
    pub profile: String,
    pub safe_mode: String,
    pub diff_mode: String,
    pub successful: bool,
    pub cancelled: bool,
    pub files_copied: u32,
    pub files_skipped: u32,
    pub errors: u32,
    pub result_path: Option<String>,
    pub archives: Vec<String>,
    pub staging_dir: String,
    pub critical_findings: usize,
}

/// A `export:progress` event. `step` is populated only on step boundaries, so the UI can
/// show "5/8: text dump" separately from the stream of log lines.
#[derive(Debug, Clone, Serialize)]
pub struct ExportProgressEvent {
    pub run_id: String,
    pub message: Option<String>,
    pub step: Option<String>,
    pub step_finished: bool,
}

/// A `export:finished` event. Exactly one of `report`/`error` is set.
#[derive(Debug, Clone, Serialize)]
pub struct ExportFinishedEvent {
    pub run_id: String,
    pub report: Option<ExportReport>,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
}

/// A `watch:changed` event.
#[derive(Debug, Clone, Serialize)]
pub struct WatchChangedEvent {
    pub changed_paths: Vec<String>,
    /// True when more paths changed than one notification carries, so `changed_paths` is
    /// a sample rather than the whole story. The UI says so instead of showing a partial
    /// list as if it were complete.
    pub truncated: bool,
}

/// A `watch:degraded` event (audit 2026-09-07, L-2): the OS ran out of watch
/// descriptors partway through subscribing, so part of the project is not being
/// watched — silently, from the user's side, since the indicator still shows the watch
/// as on. Emitted at most once per watch session: the situation does not change once it
/// happens (the kernel-wide limit was already hit), so repeating it would only be noise.
#[derive(Debug, Clone, Serialize)]
pub struct WatchDegradedEvent {
    /// The directory whose subscription failed, if the failure happened while adding
    /// one discovered after startup — `None` for a limit hit during the initial scan,
    /// where no single directory is more "the" cause than the others.
    pub directory: Option<String>,
}

// --- History ----------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct HistoryEntry {
    /// The run's id in the history database, which `compare_export_runs` takes.
    pub id: i64,
    pub project_name: String,
    pub project_root: String,
    pub started_at: i64,
    pub started_at_utc: String,
    pub successful: bool,
    pub cancelled: bool,
    /// Only two runs that each recorded a snapshot can be compared.
    pub produced_snapshot: bool,
    pub profile: Option<String>,
    pub safe_mode: Option<String>,
    pub diff_mode: Option<String>,
    pub files_copied: Option<i64>,
    pub bytes_total: Option<i64>,
    pub tokens_est: Option<i64>,
    pub redacted_count: Option<i64>,
    pub result_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HistoryReport {
    pub project: Option<String>,
    pub runs: Vec<HistoryEntry>,
}

// --- Analytics --------------------------------------------------------------------

/// The subset of `PROJECT_PROFILE.json` the Analytics page shows.
///
/// `Deserialize` as well as `Serialize`: this is read back from a bundle that a past
/// export wrote, so the same declaration serves both directions and cannot drift.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectProfileSummary {
    pub project_type: String,
    pub detected_stack: Vec<String>,
    pub risk_level: String,
    pub risk_reasons: Vec<String>,
    pub files: usize,
    pub folders: usize,
    pub total_size_bytes: u64,
}

// --- Sterile copy -------------------------------------------------------------------

/// The aggregate counts from `homedeck_sanitize::SterileCopySummary`, reshaped with
/// `serde`'s default field names so the frontend reads it unchanged.
#[derive(Debug, Clone, Serialize)]
pub struct SanitizeSummary {
    pub total_files: usize,
    pub stripped_and_formatted: usize,
    pub stripped_only_no_formatter_found: usize,
    pub skipped_unsupported_language: usize,
    pub skipped_sensitive_or_redacted: usize,
    pub errors: usize,
}

/// One file's disposition. `outcome` is the same fixed label
/// `homedeck_sanitize::FileOutcome::label()` already gives the CLI's `--json` output, so
/// the two front ends agree on the vocabulary without either depending on the other.
#[derive(Debug, Clone, Serialize)]
pub struct SanitizeFileOutcome {
    pub path: String,
    pub outcome: &'static str,
    /// A stable token the frontend translates. `detail` keeps the English prose for
    /// anything that wants the raw wording (a log, a copied line).
    pub detail_kind: &'static str,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SanitizeReport {
    pub source: String,
    pub destination: String,
    pub safety_mode: String,
    /// Present only when the run was asked for an archive (ZIP, 7z or RAR). Reported
    /// separately from `destination` because when the user asked for an archive only,
    /// the destination was a scratch folder that no longer exists.
    pub archive: Option<SanitizeArchive>,
    pub summary: SanitizeSummary,
    pub files: Vec<SanitizeFileOutcome>,
}

/// The archive a sterile copy produced. `bytes` stays a number — formatting is the
/// frontend's job, and byte-based reporting is preserved everywhere (invariant I4).
#[derive(Debug, Clone, Serialize)]
pub struct SanitizeArchive {
    pub path: String,
    /// The container actually written — the file name may have chosen it.
    pub format: String,
    pub file_count: usize,
    pub bytes: u64,
}

/// A `sanitize:finished` event. Exactly one of `report`/`error` is set.
///
/// There is no `sanitize:progress` counterpart to `export:progress`:
/// `homedeck_sanitize::run_sterile_copy` processes every file in one `rayon` sweep and
/// reports no intermediate progress today, so nothing would ever be sent on such a
/// channel. Adding one that never fires would be a UI promise the backend cannot keep.
#[derive(Debug, Clone, Serialize)]
pub struct SanitizeFinishedEvent {
    pub run_id: String,
    pub report: Option<SanitizeReport>,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
}

// --- Explain ------------------------------------------------------------------------

/// Why one file did, or did not, end up in an export.
///
/// A straight rendering of `homedeck_engine::explain::FileExplanation`, which is the
/// same value the CLI's `explain` command reports — the two surfaces cannot disagree
/// about a file because there is only one answer.
#[derive(Debug, Clone, Serialize)]
pub struct FileExplanation {
    pub file: String,
    pub profile: String,
    pub safe_mode: String,
    pub diff_mode: String,
    pub verdict: String,
    pub reason: String,
    pub group: Option<String>,
    pub severity: Option<String>,
    pub size: Option<u64>,
    pub skipped_directory: Option<String>,
    pub exists_on_disk: bool,
}

// --- Single-file export -------------------------------------------------------------

/// A `onefile:progress` event: `done` of `total` planned files have been processed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SingleFileProgressEvent {
    pub run_id: String,
    pub done: usize,
    pub total: usize,
}

/// A `onefile:finished` event. `ok` means the document was written; `cancelled` means
/// the user stopped the run and no file was left behind; otherwise `error` says why it
/// failed. The counts are zero and `output_paths` empty unless `ok`. `output_bytes` is
/// the size on disk of every written part together, unformatted (invariant I4), and
/// `estimated_tokens` stands beside it. `output_path` is the first of `output_paths`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SingleFileFinishedEvent {
    pub run_id: String,
    pub ok: bool,
    pub cancelled: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    pub output_path: Option<String>,
    /// Every file written, in part order.
    pub output_paths: Vec<String>,
    pub files_written: usize,
    pub skipped_binary: usize,
    pub skipped_too_large: usize,
    pub skipped_unreadable: usize,
    /// Files the plan or the chosen scope left out.
    pub excluded_by_plan: usize,
    pub redacted_substitutions: u32,
    pub output_bytes: u64,
    pub estimated_tokens: u64,
}

/// What `plan_single_file` returns: the export computed without writing anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SingleFilePlanReport {
    pub files: Vec<SingleFilePlanFile>,
    /// Bytes of the whole output, every part included.
    pub total_bytes: u64,
    pub estimated_tokens: u64,
    pub parts: usize,
    pub skipped_binary: usize,
    pub skipped_too_large: usize,
    pub skipped_unreadable: usize,
    /// Files the plan or the chosen scope left out.
    pub excluded_by_plan: usize,
    pub warnings: Vec<String>,
}

/// What `copy_single_file` returns for the frontend to put on the clipboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SingleFileClipboard {
    pub text: String,
    pub bytes: u64,
    pub estimated_tokens: u64,
}

// --- System -------------------------------------------------------------------------

/// What `system_snapshot` returns: processes with their rates, and the ports.
#[derive(Debug, Clone, Serialize)]
pub struct SystemSnapshotReport {
    pub processes: Vec<ProcessSample>,
    pub ports: Vec<PortInfo>,
    pub taken_at_unix: i64,
    pub logical_cpus: u32,
    pub total_memory_bytes: Option<u64>,
    pub available_memory_bytes: Option<u64>,
}

// --- Disk ---------------------------------------------------------------------------

/// A `disk:progress` event: the files counted so far.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiskProgressEvent {
    pub run_id: String,
    pub files_seen: u64,
}

/// A `disk:finished` event. `report` is present exactly when `ok`; a cancelled scan
/// carries neither a report nor an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiskFinishedEvent {
    pub run_id: String,
    pub ok: bool,
    pub cancelled: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    pub report: Option<DiskReport>,
}

// --- Inventory ----------------------------------------------------------------------

/// An `inventory:progress` event: which section is starting or has finished. Names and
/// states only; no command output travels here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InventoryProgressEvent {
    pub run_id: String,
    #[serde(flatten)]
    pub progress: homedeck_inventory::InventoryProgress,
}

/// An `inventory:finished` event. `result` is present exactly when `ok`; its `folder` has
/// no `\\?\` prefix. A cancelled run is `ok` with `cancelled` set and what was collected
/// before it stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InventoryFinishedEvent {
    pub run_id: String,
    pub ok: bool,
    pub cancelled: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    pub result: Option<homedeck_inventory::InventoryReport>,
}

// --- Archive capabilities -----------------------------------------------------------

/// Which optional archive writers this machine can use. `rar_tool` is the RAR
/// executable that would be run, or `null` when RAR output is unavailable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ArchiveCapabilities {
    pub rar_tool: Option<String>,
}

// --- Transcription ------------------------------------------------------------------

/// A `transcribe:event`: everything a run reports, in order, with the run it belongs to.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscribeEventPayload {
    pub run_id: String,
    #[serde(flatten)]
    pub event: homedeck_transcribe::TranscribeEvent,
}

/// A `transcribe:resources` reading, about once a second while a run works.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscribeResourcesEvent {
    pub run_id: String,
    pub sample: homedeck_transcribe::ResourceSample,
}

/// A `transcribe:finished` event, exactly one per run. `result` is present exactly when
/// `ok`; a cancelled run is `ok` with `cancelled` set and the jobs that finished.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscribeFinishedEvent {
    pub run_id: String,
    pub ok: bool,
    pub cancelled: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    pub result: Option<homedeck_transcribe::TranscribeReport>,
}

/// A `transcribe:compare` event.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscribeCompareEventPayload {
    pub run_id: String,
    #[serde(flatten)]
    pub event: homedeck_transcribe::CompareEvent,
}

/// A `transcribe:compare-finished` event, exactly one per comparison.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscribeCompareFinishedEvent {
    pub run_id: String,
    pub ok: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    pub result: Option<homedeck_transcribe::CompareReport>,
}

/// A `transcribe:update` event: one item's phase and bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TranscribeUpdateEventPayload {
    pub run_id: String,
    #[serde(flatten)]
    pub event: homedeck_transcribe_updates::ApplyEvent,
}

/// A `transcribe:update-finished` event, exactly one per update run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TranscribeUpdateFinishedEvent {
    pub run_id: String,
    pub ok: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<&'static str>,
    pub result: Option<homedeck_transcribe_updates::ApplyReport>,
}
