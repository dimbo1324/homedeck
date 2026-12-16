// The archive's upkeep and the collector's extras: the account's dialogs for the library,
// a recheck, digging deeper, a trim with its preview, a repair, and the move from ChatImport.
// Every action that deletes asks for a preview first; the backend refuses the rest.
import { create } from "zustand";

import {
  telegramBackfillDeeper,
  telegramDialogs,
  telegramImportApply,
  telegramImportPreview,
  telegramRecheck,
  telegramRepair,
  telegramTrim,
  telegramTrimPreview,
} from "@/api/client";
import type {
  TelegramCheckIssue,
  TelegramDialog,
  TelegramImportPreview,
  TelegramTrimShare,
  TelegramTrimSummary,
} from "@/api/types";
import type { TranslationKey } from "@/i18n/translate";
import { pushToast, reportError } from "@/store/toasts";

import { loadTelegramArchive } from "./archive";
import { addLibraryEntry, loadCollector, loadTelegramLibrary } from "./collector";

export interface TelegramUpkeepState {
  /** One action at a time; its buttons stay disabled until it answers. */
  working: boolean;
  dialogs: TelegramDialog[] | null;
  trimShare: TelegramTrimShare;
  /** `null` is every chat. */
  trimChat: number | null;
  trimPreview: TelegramTrimSummary | null;
  trimmed: TelegramTrimSummary | null;
  repaired: TelegramCheckIssue[] | null;
  importFolder: string;
  importPreview: TelegramImportPreview | null;
}

const initial: TelegramUpkeepState = {
  working: false,
  dialogs: null,
  trimShare: 25,
  trimChat: null,
  trimPreview: null,
  trimmed: null,
  repaired: null,
  importFolder: "",
  importPreview: null,
};

export const useTelegramUpkeep = create<TelegramUpkeepState>()(() => ({ ...initial }));

export function resetTelegramUpkeep(): void {
  useTelegramUpkeep.setState({ ...initial });
}

/** Runs one action with the buttons disabled; a failure becomes a toast under `failureKey`. */
async function working<T>(failureKey: TranslationKey, run: () => Promise<T>): Promise<T | null> {
  if (useTelegramUpkeep.getState().working) return null;
  useTelegramUpkeep.setState({ working: true });
  try {
    return await run();
  } catch (error) {
    reportError(failureKey, error);
    return null;
  } finally {
    useTelegramUpkeep.setState({ working: false });
  }
}

export async function loadDialogs(): Promise<void> {
  const dialogs = await working("telegram.dialogs.failed", telegramDialogs);
  if (dialogs !== null) useTelegramUpkeep.setState({ dialogs });
}

/** Adds a dialog to the library under its title, then marks it as added. */
export async function addDialog(dialog: TelegramDialog): Promise<void> {
  await addLibraryEntry(dialog.reference, dialog.title);
  useTelegramUpkeep.setState((state) => ({
    dialogs:
      state.dialogs?.map((item) =>
        item.chat_id === dialog.chat_id ? { ...item, in_library: true } : item,
      ) ?? null,
  }));
}

export async function recheckNow(chat: number | null): Promise<void> {
  const count = await working("telegram.upkeep.recheckFailed", () => telegramRecheck(chat, null));
  if (count !== null) {
    pushToast("success", "telegram.upkeep.recheckStarted", { params: { count } });
  }
}

export async function digDeeper(chat: number | null): Promise<void> {
  const count = await working("telegram.upkeep.deeperFailed", () => telegramBackfillDeeper(chat));
  if (count !== null) {
    pushToast("success", "telegram.upkeep.deeperDone", { params: { count } });
    void loadTelegramArchive();
  }
}

export function chooseTrim(share: TelegramTrimShare, chat: number | null): void {
  useTelegramUpkeep.setState({
    trimShare: share,
    trimChat: chat,
    trimPreview: null,
    trimmed: null,
  });
}

export async function previewTrim(): Promise<void> {
  const { trimShare, trimChat } = useTelegramUpkeep.getState();
  const preview = await working("telegram.upkeep.trimFailed", () =>
    telegramTrimPreview(trimShare, trimChat),
  );
  if (preview !== null) useTelegramUpkeep.setState({ trimPreview: preview, trimmed: null });
}

/** Deletes what the preview showed. Without a preview there is nothing to confirm. */
export async function confirmTrim(): Promise<void> {
  const { trimPreview, trimShare, trimChat } = useTelegramUpkeep.getState();
  if (trimPreview === null) return;
  const done = await working("telegram.upkeep.trimFailed", () => telegramTrim(trimShare, trimChat));
  if (done !== null) {
    useTelegramUpkeep.setState({ trimmed: done, trimPreview: null });
    void loadTelegramArchive();
  }
}

export async function repairArchive(): Promise<void> {
  const issues = await working("telegram.upkeep.repairFailed", telegramRepair);
  if (issues !== null) {
    useTelegramUpkeep.setState({ repaired: issues });
    void loadTelegramArchive();
  }
}

const importFolder = (): string | null => {
  const folder = useTelegramUpkeep.getState().importFolder.trim();
  return folder.length > 0 ? folder : null;
};

export async function previewImport(): Promise<void> {
  const preview = await working("telegram.import.failed", () =>
    telegramImportPreview(importFolder()),
  );
  if (preview !== null) useTelegramUpkeep.setState({ importPreview: preview });
}

export async function applyImport(): Promise<void> {
  if (useTelegramUpkeep.getState().importPreview === null) return;
  const done = await working("telegram.import.failed", () => telegramImportApply(importFolder()));
  if (done !== null) {
    useTelegramUpkeep.setState({ importPreview: done });
    void loadCollector();
    void loadTelegramLibrary();
    void loadTelegramArchive();
  }
}
