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
