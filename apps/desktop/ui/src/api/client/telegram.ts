import type {
  TelegramArchiveChoice,
  TelegramArchiveStatus,
  TelegramCheckIssue,
  TelegramExportResult,
} from "../types";
import { call } from "./core";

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
