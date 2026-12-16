// Mirrors of the archive payloads of the Telegram module (`dto/telegram.rs`). snake_case,
// as serde writes. Nothing here carries a message's text or a sender's name.

export type TelegramArchiveSource = "demo" | "setting" | "existing_archive" | "default";

export interface TelegramChatSummary {
  chat_id: number;
  title: string;
  folder: string;
  records: number;
  parts: number;
  bytes: number;
  /** UTC seconds of the oldest message kept. */
  oldest: number | null;
  newest: number | null;
  phase: string;
  /** `manual_trim_50`, `disk`, `manual_delete`, ...; null when nothing was cut. */
  floor_reason: string | null;
}

export interface TelegramArchiveStatus {
  root: string;
  source: TelegramArchiveSource;
  is_demo: boolean;
  exists: boolean;
  cloud_synced: boolean;
  chats: TelegramChatSummary[];
  records: number;
  bytes: number;
  unreadable_chats: number;
}

export type TelegramArchiveChoice =
  { kind: "path"; path: string } | { kind: "demo" } | { kind: "default" };

export type TelegramCheckSeverity = "error" | "warning" | "info";

export interface TelegramCheckIssue {
  chat_id: number | null;
  folder: string;
  severity: TelegramCheckSeverity;
  message: string;
}

export interface TelegramExportResult {
  path: string;
  records: number;
  skipped: number;
}

// --- The collector (Q69, stage T5) -------------------------------------------------

/** What the running collector is doing; mirrors `RunState`. */
export type TelegramCollectorState =
  | "not_configured"
  | "need_login"
  | "starting"
  | "running"
  | "paused"
  | "stopping"
  | "stopped"
  | "error";

export type TelegramBackfillKind =
  "running" | "waiting" | "paused" | "disk_stopped" | "retrying" | "done" | "no_access" | "idle";

export interface TelegramCollectorChat {
  chat_id: number;
  title: string;
  phase: string;
  last_id: number;
  records: number;
  newest: number | null;
  oldest: number | null;
  paused: boolean;
  /** A short code such as `access_lost`; never a message or a name. */
  error: string | null;
  backfill_kind: TelegramBackfillKind;
  backfill_progress: number | null;
  backfill_month: string | null;
  /** UTC seconds of the last comparison with Telegram. */
  last_recheck: number | null;
}

export interface TelegramDiskView {
  free_bytes: number;
  low_bytes: number;
  high_bytes: number;
}

export interface TelegramFloodWait {
  chat_id: number;
  seconds: number;
}

export interface TelegramCollectorStatus {
  state: TelegramCollectorState;
  chats: TelegramCollectorChat[];
  disk: TelegramDiskView | null;
  flood_waits: TelegramFloodWait[];
  warnings: string[];
  /** The last lookup of every enabled library entry, matched to an entry by `reference`. */
  library: TelegramLibraryLookup[];
  /** Every enabled entry was looked up at least once since the collector started. */
  library_synced: boolean;
}

export type TelegramLookupStatus =
  "found" | "need_to_join" | "not_found" | "ambiguous" | "not_a_chat" | "lookup_failed";

export interface TelegramLibraryLookup {
  reference: string;
  status: TelegramLookupStatus;
  chat_id: number | null;
}

export type TelegramLoginStep = "need_phone" | "need_code" | "need_password" | "authorized";

export interface TelegramLoginEvent {
  step: TelegramLoginStep;
  problem: string | null;
  wait_seconds: number | null;
}

/** The account's half of the module's state. The hash itself never leaves the backend. */
export interface TelegramSettingsView {
  api_id: number;
  api_hash_stored: boolean;
  credential_store_ok: boolean;
  collection_enabled: boolean;
  media: TelegramMediaSettings;
}

/** The kinds of media the collector may download; mirrors `settings::MEDIA_TYPES`. */
export type TelegramMediaType =
  "photo" | "voice" | "video_note" | "video" | "audio" | "document" | "sticker";

/** Media downloads: off by default; applies at the collector's next start. */
export interface TelegramMediaSettings {
  enabled: boolean;
  types: TelegramMediaType[];
  max_file_mb: number;
}

/** One group or channel of the account, for adding it to the library. */
export interface TelegramDialog {
  chat_id: number;
  kind: string;
  title: string;
  username: string | null;
  /** What to add to the library: `@username`, else the numeric id. */
  reference: string;
  in_library: boolean;
}

/** The shares of the oldest history a trim may remove. */
export type TelegramTrimShare = 25 | 50 | 75;

export interface TelegramTrimChat {
  chat_id: number;
  title: string;
  records: number;
}

export interface TelegramTrimSummary {
  applied: boolean;
  percent: TelegramTrimShare;
  records: number;
  parts: number;
  bytes: number;
  chats: TelegramTrimChat[];
}

export interface TelegramImportSkipped {
  key: string;
  reason: string;
}

/** What importing ChatImport's settings would do, or did. `api_hash` only says one was found. */
export interface TelegramImportPreview {
  source: string;
  applied: boolean;
  imported: string[];
  skipped: TelegramImportSkipped[];
  api_hash: boolean;
  library: string | null;
  library_entries: number;
  library_kept: boolean;
  archive_root: string | null;
}

export interface TelegramLibraryEntry {
  /** Position in `chats.toml`; edits by position never expose an invitation hash. */
  index: number;
  reference: string;
  name: string | null;
  enabled: boolean;
}

export type TelegramLibraryAction = "enable" | "disable";
