// Mirrors of `homedeck-transcribe` and `homedeck-transcribe-updates`, and the desktop's
// event payloads around them (module "Transcription", Q68). snake_case, as serde writes.

export type TranscribeOutputFormat = "markdown" | "text" | "pdf" | "json";
export type TranscribeDocumentLanguage = "en" | "ru";
export type TranscribeDevice = "auto" | "cpu";
/** How the engine finds speech before recognising it; `standard` is its own setting. */
export type TranscribeSpeechDetection = "off" | "sensitive" | "standard" | "strict";

export type TranscribeSpeakerMode =
  { mode: "auto"; max: number } | { mode: "exact"; count: number } | { mode: "off" };

export interface TranscribeFileOverride {
  path: string;
  language: string | null;
  track: number | null;
}

export interface TranscribeOptions {
  inputs: string[];
  recursive: boolean;
  language: string;
  overrides: TranscribeFileOverride[];
  model: string | null;
  speakers: TranscribeSpeakerMode;
  track: number;
  hotwords_file: string | null;
  speech_detection: TranscribeSpeechDetection;
  clean_audio: boolean;
  device: TranscribeDevice;
  formats: TranscribeOutputFormat[];
  document_language: TranscribeDocumentLanguage;
  /** `null` is the Desktop; the desktop command fills it in. */
  destination: string | null;
  parallel: number;
  threads_per_job: number | null;
  tools_dir: string | null;
}

export interface TranscribeSettings {
  schema_version: number;
  tools_dir: string | null;
  language: string;
  model_preferences: Record<string, string>;
  speakers: TranscribeSpeakerMode;
  speech_detection: TranscribeSpeechDetection;
  clean_audio: boolean;
  device: TranscribeDevice;
  formats: TranscribeOutputFormat[];
  recursive: boolean;
  parallel: number;
  threads_per_job: number | null;
  destination: string | null;
}

export type TranscribeInputProblem =
  | { code: "not_found" }
  | { code: "link" }
  | { code: "unsupported_extension" }
  | { code: "not_media" }
  | { code: "no_audio"; track: number }
  | { code: "too_long"; duration_secs: number; max_secs: number }
  | { code: "unreadable"; reason: string };

export interface TranscribeDiscoveredInput {
  path: string;
  name: string;
  size_bytes: number;
  duration_secs: number | null;
  audio_tracks: number | null;
  problem: TranscribeInputProblem | null;
}

export interface TranscribeDiscovery {
  inputs: TranscribeDiscoveredInput[];
  searched_folders: string[];
}

export interface TranscribeJobPlan {
  job: number;
  source: string;
  name: string;
  output_folder: string;
  size_bytes: number;
  duration_secs: number | null;
  language: string;
  track: number;
  model_id: string;
  model_title: string;
}

export interface TranscribeMemoryForecast {
  needed_bytes: number;
  available_bytes: number | null;
  total_bytes: number | null;
  fits: boolean;
}

export interface TranscribeRunPlan {
  batch_folder: string | null;
  jobs: TranscribeJobPlan[];
  rejected: TranscribeDiscoveredInput[];
  forecast: TranscribeMemoryForecast;
  threads_per_job: number;
  warnings: string[];
}

export type TranscribeStage =
  | "queued"
  | "extracting_audio"
  | "loading_model"
  | "detecting_speech"
  | "recognising"
  | "separating_speakers"
  | "retrying_on_cpu"
  | "writing_documents"
  | "printing_pdf"
  | "done"
  | "failed"
  | "skipped"
  | "cancelled";

export type TranscribeProcessKind = "ffmpeg" | "engine" | "browser";
export type TranscribeLogLevel = "info" | "warning" | "error";

export interface TranscribeOverall {
  done_percent: number;
  elapsed_secs: number;
  eta_secs: number | null;
  jobs_total: number;
  jobs_done: number;
  jobs_failed: number;
  jobs_running: number;
}

export type TranscribeJobStatus = "done" | "failed" | "skipped" | "cancelled";
export type TranscribeOutputKind = "markdown" | "text" | "pdf" | "json" | "log";

export interface TranscribeOutputFile {
  kind: TranscribeOutputKind;
  path: string;
}

export interface TranscribeJobResult {
  job: number;
  status: TranscribeJobStatus;
  outputs: TranscribeOutputFile[];
  error_code: string | null;
  error: string | null;
  warnings: string[];
  device_used: TranscribeDevice | null;
  elapsed_secs: number;
  duration_secs: number | null;
  speakers: number | null;
  segments: number;
}

export type TranscribeEvent =
  | { kind: "planned"; plan: TranscribeRunPlan }
  | {
      kind: "stage";
      job: number;
      stage: TranscribeStage;
      pid: number | null;
      process: TranscribeProcessKind | null;
    }
  | { kind: "progress"; job: number; percent: number; processed_secs: number | null }
  | {
      kind: "log";
      job: number | null;
      level: TranscribeLogLevel;
      at_unix_ms: number;
      message: string;
    }
  | { kind: "job_finished"; result: TranscribeJobResult }
  | { kind: "overall"; overall: TranscribeOverall };

export interface TranscribeReport {
  schema_version: number;
  started_utc: string;
  finished_utc: string;
  batch_folder: string | null;
  jobs: TranscribeJobResult[];
  cancelled: boolean;
}

/** `transcribe:event`. */
export type TranscribeEventPayload = { run_id: string } & TranscribeEvent;

export interface TranscribeProcessLoad {
  job: number;
  pid: number;
  kind: TranscribeProcessKind;
  cpu_percent: number | null;
  memory_bytes: number | null;
}

export interface TranscribeResourceSample {
  at_unix_ms: number;
  cpu_percent: number | null;
  logical_cpus: number;
  memory_total_bytes: number | null;
  memory_available_bytes: number | null;
  gpu_percent: number | null;
  gpu_memory_bytes: number | null;
  processes: TranscribeProcessLoad[];
}

/** `transcribe:resources`, about once a second while a run works. */
export interface TranscribeResourcesEvent {
  run_id: string;
  sample: TranscribeResourceSample;
}

/** `transcribe:finished`, exactly once per run. `result` is present exactly when `ok`. */
export interface TranscribeFinishedEvent {
  run_id: string;
  ok: boolean;
  cancelled: boolean;
  error: string | null;
  error_code?: string;
  result: TranscribeReport | null;
}

// --- Tools and catalog -------------------------------------------------------------

export type TranscribeCatalogLayer = "built_in" | "remote" | "local";
export type TranscribeEngineBuild = "gpu" | "cpu";
export type TranscribeCompanionRole = "vad" | "speaker_embedder";
export type TranscribeToolsDirSource = "setting" | "homedeck_env" | "legacy_env" | "default";

export interface TranscribeEngineStatus {
  build: TranscribeEngineBuild;
  executable: string | null;
  version: string | null;
  managed: boolean;
  previous_version: string | null;
  backends: string[];
  problem: string | null;
}

export interface TranscribeExternalTool {
  path: string | null;
  version: string | null;
}

export interface TranscribeModelStatus {
  id: string;
  title: string;
  layer: TranscribeCatalogLayer;
  file: string;
  present: boolean;
  size_bytes: number | null;
  languages: string[] | null;
  hotwords: boolean;
  license: string;
  approx_ram_mb: number;
  compatible: boolean;
  /** `not_installed`, `engine_missing`, `backend_unknown`, `engine_too_old`. */
  problem: string | null;
  has_previous: boolean;
}

export interface TranscribeCompanionStatus {
  id: string;
  role: TranscribeCompanionRole;
  title: string;
  layer: TranscribeCatalogLayer;
  file: string;
  present: boolean;
  size_bytes: number | null;
  license: string;
}

export interface TranscribeToolsStatus {
  tools_dir: string;
  tools_dir_source: TranscribeToolsDirSource;
  tools_dir_ascii: boolean;
  engines: TranscribeEngineStatus[];
  models: TranscribeModelStatus[];
  companions: TranscribeCompanionStatus[];
  ffmpeg: TranscribeExternalTool;
  ffprobe: TranscribeExternalTool;
  pdf_browser: string | null;
  effective_models: Record<string, string>;
  catalog_problems: string[];
  logical_cpus: number;
  total_memory_bytes: number | null;
  available_memory_bytes: number | null;
  ready: boolean;
}

export interface TranscribeHfFile {
  repo: string;
  file: string;
  revision?: string;
}

/** A catalog model as the local layer stores it. */
export interface TranscribeModelEntry {
  id: string;
  title: string;
  backend: string;
  engine_backend: string;
  source: TranscribeHfFile;
  sha256?: string;
  size_bytes?: number;
  languages?: string[];
  hotwords: boolean;
  approx_ram_mb: number;
  license: string;
  min_engine?: string;
  notes?: string;
}

// --- Model comparison --------------------------------------------------------------

export interface TranscribeCompareOptions {
  input: string;
  language: string;
  start_secs: number;
  fragment_secs: number;
  models: string[];
  device: TranscribeDevice;
  track: number;
  speech_detection: TranscribeSpeechDetection;
  clean_audio: boolean;
  tools_dir: string | null;
}

export interface TranscribeCompareResult {
  model_id: string;
  model_title: string;
  ok: boolean;
  elapsed_secs: number;
  speed: number | null;
  text: string;
  segments: number;
  error_code: string | null;
  error: string | null;
}

export type TranscribeCompareEvent =
  | { kind: "started"; index: number; total: number; model_id: string }
  | { kind: "finished"; index: number; total: number; result: TranscribeCompareResult };

export interface TranscribeCompareReport {
  input: string;
  language: string;
  start_secs: number;
  fragment_secs: number;
  results: TranscribeCompareResult[];
  cancelled: boolean;
}

/** `transcribe:compare`. */
export type TranscribeCompareEventPayload = { run_id: string } & TranscribeCompareEvent;

/** `transcribe:compare-finished`, exactly once per comparison. */
export interface TranscribeCompareFinishedEvent {
  run_id: string;
  ok: boolean;
  error: string | null;
  error_code?: string;
  result: TranscribeCompareReport | null;
}

// --- Updates -----------------------------------------------------------------------

export type TranscribeItemState = "up_to_date" | "update_available" | "not_installed" | "unknown";

export interface TranscribeEngineUpdate {
  build: TranscribeEngineBuild;
  state: TranscribeItemState;
  installed_version: string | null;
  latest_version: string | null;
  asset: string | null;
  size_bytes: number | null;
  sha256: string | null;
  published_utc: string | null;
  release_url: string | null;
  error: string | null;
}

export interface TranscribeFileUpdate {
  id: string;
  title: string;
  kind: "model" | "companion";
  role: TranscribeCompanionRole | null;
  file: string;
  state: TranscribeItemState;
  installed_sha256: string | null;
  latest_sha256: string | null;
  size_bytes: number | null;
  revision: string | null;
  last_modified_utc: string | null;
  error: string | null;
}

export interface TranscribeCatalogUpdate {
  state: TranscribeItemState;
  installed_sha256: string | null;
  latest_sha256: string | null;
  added_models: string[];
  error: string | null;
}

export interface TranscribeNewsItem {
  kind: "model_repository" | "engine_release";
  title: string;
  url: string;
  published_utc: string | null;
}

export interface TranscribeUpdateCheck {
  checked_utc: string;
  engines: TranscribeEngineUpdate[];
  files: TranscribeFileUpdate[];
  catalog: TranscribeCatalogUpdate;
  news: TranscribeNewsItem[];
  /** Watched sources that could not be read, as readable reasons. */
  news_errors?: string[];
}

export interface TranscribeUpdateSelection {
  engines: TranscribeEngineBuild[];
  files: string[];
  catalog: boolean;
}

export type TranscribeApplyPhase =
  | "downloading"
  | "verifying"
  | "extracting"
  | "smoke_test"
  | "installing"
  | "done"
  | "failed"
  | "cancelled";

export interface TranscribeApplyEvent {
  item: string;
  index: number;
  total: number;
  phase: TranscribeApplyPhase;
  bytes_done: number;
  bytes_total: number | null;
  error: string | null;
}

export interface TranscribeAppliedItem {
  item: string;
  ok: boolean;
  installed: string | null;
  error_code: string | null;
  error: string | null;
}

export interface TranscribeApplyReport {
  items: TranscribeAppliedItem[];
  cancelled: boolean;
}

export type TranscribeRollbackTarget =
  { kind: "engine"; build: TranscribeEngineBuild } | { kind: "file"; id: string };

/** `transcribe:update`. */
export type TranscribeUpdateEventPayload = { run_id: string } & TranscribeApplyEvent;

/** `transcribe:update-finished`, exactly once per update run. */
export interface TranscribeUpdateFinishedEvent {
  run_id: string;
  ok: boolean;
  error: string | null;
  error_code?: string;
  result: TranscribeApplyReport | null;
}
