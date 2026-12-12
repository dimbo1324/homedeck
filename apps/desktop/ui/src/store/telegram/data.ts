// The Data slide: the read-only check and the JSON export of one chat. Neither changes a
// message; the export writes one file into the archive's `_exports` folder.
import { create } from "zustand";

import { telegramCheck, telegramExportJson } from "@/api/client";
import type { TelegramCheckIssue, TelegramExportResult } from "@/api/types";
import { reportError } from "@/store/toasts";

export interface TelegramDataState {
  checking: boolean;
  issues: TelegramCheckIssue[] | null;
  exporting: boolean;
  /** Sender names are left out of an export unless this is switched on. */
  names: boolean;
  exported: TelegramExportResult | null;
}

const initial: TelegramDataState = {
  checking: false,
  issues: null,
  exporting: false,
  names: false,
  exported: null,
};

export const useTelegramData = create<TelegramDataState>()(() => ({ ...initial }));

export function resetTelegramData(): void {
  useTelegramData.setState({ ...initial });
}

export async function runTelegramCheck(): Promise<void> {
  if (useTelegramData.getState().checking) return;
  useTelegramData.setState({ checking: true, issues: null });
  try {
    useTelegramData.setState({ issues: await telegramCheck() });
  } catch (error) {
    reportError("telegram.data.checkFailed", error);
  } finally {
    useTelegramData.setState({ checking: false });
  }
}

export async function runTelegramExport(chatId: number): Promise<void> {
  const { exporting, names } = useTelegramData.getState();
  if (exporting) return;
  useTelegramData.setState({ exporting: true, exported: null });
  try {
    useTelegramData.setState({ exported: await telegramExportJson(chatId, names) });
  } catch (error) {
    reportError("telegram.data.exportFailed", error);
  } finally {
    useTelegramData.setState({ exporting: false });
  }
}
