import type {
  TelegramArchiveChoice,
  TelegramArchiveStatus,
  TelegramCheckIssue,
  TelegramCollectorStatus,
  TelegramDialog,
  TelegramExportResult,
  TelegramImportPreview,
  TelegramLibraryAction,
  TelegramLibraryEntry,
  TelegramLoginEvent,
  TelegramMediaSettings,
  TelegramSettingsView,
  TelegramTrimShare,
  TelegramTrimSummary,
} from "../types";
import { call, on } from "./core";

/** Which archive is read and what is in it. Looking at it starts the search indexer. */
export const telegramArchiveStatus = (): Promise<TelegramArchiveStatus> =>
  call("telegram_archive_status");

export const telegramSetArchive = (choice: TelegramArchiveChoice): Promise<TelegramArchiveStatus> =>
  call("telegram_set_archive", { choice });

/** The read-only comparison of the parts, `state.json` and the media. */
export const telegramCheck = (): Promise<TelegramCheckIssue[]> => call("telegram_check");

/** One chat as a JSON file in the archive's `_exports` folder. */
export const telegramExportJson = (chatId: number, names: boolean): Promise<TelegramExportResult> =>
  call("telegram_export_json", { chatId, names });

/** Opens a link to one message; the backend refuses anything else. */
export const openTelegramLink = (url: string): Promise<void> => call("open_telegram_link", { url });

// --- The collector ---------------------------------------------------------------

/** The latest snapshot of the collector; it never waits for the engine. */
export const telegramCollectorStatus = (): Promise<TelegramCollectorStatus> =>
  call("telegram_collector_status");

/** The account's half of the settings: `api_id`, and whether the hash is stored. */
export const telegramLoadSettings = (): Promise<TelegramSettingsView> =>
  call("telegram_load_settings");

/** Writes the account's own `api_id` from my.telegram.org. */
export const telegramSetApiId = (apiId: number): Promise<TelegramSettingsView> =>
  call("telegram_set_api_id", { apiId });

/** Stores `api_hash` in the OS credential store. The value is never returned. */
export const telegramSetApiHash = (apiHash: string): Promise<TelegramSettingsView> =>
  call("telegram_set_api_hash", { apiHash });

export const telegramClearApiHash = (): Promise<TelegramSettingsView> =>
  call("telegram_clear_api_hash");

export const telegramLoginStart = (phone: string): Promise<TelegramLoginEvent> =>
  call("telegram_login_start", { phone });

export const telegramLoginCode = (code: string): Promise<TelegramLoginEvent> =>
  call("telegram_login_code", { code });

export const telegramLoginPassword = (password: string): Promise<TelegramLoginEvent> =>
  call("telegram_login_password", { password });

export const telegramLogout = (): Promise<TelegramCollectorStatus> => call("telegram_logout");

export const telegramStartCollection = (): Promise<TelegramCollectorStatus> =>
  call("telegram_start_collection");

export const telegramStopCollection = (): Promise<TelegramCollectorStatus> =>
  call("telegram_stop_collection");

/** Pauses one chat, or every chat when `chat` is null. */
export const telegramPauseCollection = (chat: number | null): Promise<TelegramCollectorStatus> =>
  call("telegram_pause_collection", { chat });

export const telegramResumeCollection = (chat: number | null): Promise<TelegramCollectorStatus> =>
  call("telegram_resume_collection", { chat });

export const telegramLibrary = (): Promise<TelegramLibraryEntry[]> => call("telegram_library");

export const telegramLibraryAdd = (
  reference: string,
  name: string | null,
): Promise<TelegramLibraryEntry[]> => call("telegram_library_add", { reference, name });

export const telegramLibrarySetEnabled = (
  index: number,
  action: TelegramLibraryAction,
): Promise<TelegramLibraryEntry[]> => call("telegram_library_set_enabled", { index, action });

export const telegramLibraryRemove = (index: number): Promise<TelegramLibraryEntry[]> =>
  call("telegram_library_remove", { index });

// --- Upkeep, dialogs, media and the move from ChatImport ------------------------------

/** The account's groups and channels; needs a running collector. */
export const telegramDialogs = (): Promise<TelegramDialog[]> => call("telegram_dialogs");

/** Compares the recent days of one chat, or of every chat, with Telegram. */
export const telegramRecheck = (chat: number | null, days: number | null): Promise<number> =>
  call("telegram_recheck", { chat, days });

/** Lowers the floor so the collector fetches older history again. */
export const telegramBackfillDeeper = (chat: number | null): Promise<number> =>
  call("telegram_backfill_deeper", { chat });

/** What a trim would remove. Reads only. */
export const telegramTrimPreview = (
  percent: TelegramTrimShare,
  chat: number | null,
): Promise<TelegramTrimSummary> => call("telegram_trim_preview", { percent, chat });

/** Deletes the oldest share of the history. Cannot be undone. */
export const telegramTrim = (
  percent: TelegramTrimShare,
  chat: number | null,
): Promise<TelegramTrimSummary> => call("telegram_trim", { percent, chat });

/** Rebuilds what can be rebuilt from the parts. */
export const telegramRepair = (): Promise<TelegramCheckIssue[]> => call("telegram_repair");

export const telegramSetMedia = (media: TelegramMediaSettings): Promise<TelegramSettingsView> =>
  call("telegram_set_media", { media });

/** What importing ChatImport's settings would do; `folder` null means its usual place. */
export const telegramImportPreview = (folder: string | null): Promise<TelegramImportPreview> =>
  call("telegram_import_preview", { folder });

export const telegramImportApply = (folder: string | null): Promise<TelegramImportPreview> =>
  call("telegram_import_apply", { folder });

/** Follows the collector's snapshots as it works. */
export const onTelegramStatus = (handler: (status: TelegramCollectorStatus) => void) =>
  on("telegram:status", handler);

/** Follows the sign-in steps, including a revocation that happens on its own. */
export const onTelegramLogin = (handler: (event: TelegramLoginEvent) => void) =>
  on("telegram:login", handler);
