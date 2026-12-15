// The collector's side of the Telegram module: whether it runs, the account's keys, the
// sign-in wizard's step, and the library of chats to collect. Everything here is driven by
// the backend; nothing connects from the webview.
import { create } from "zustand";

import {
  onTelegramLogin,
  onTelegramStatus,
  telegramClearApiHash,
  telegramCollectorStatus,
  telegramLibrary,
  telegramLibraryAdd,
  telegramLibraryRemove,
  telegramLibrarySetEnabled,
  telegramLoadSettings,
  telegramLoginCode,
  telegramLoginPassword,
  telegramLoginStart,
  telegramLogout,
  telegramPauseCollection,
  telegramResumeCollection,
  telegramSetApiHash,
  telegramSetApiId,
  telegramStartCollection,
  telegramStopCollection,
  type Unlisten,
} from "@/api/client";
import type {
  TelegramCollectorStatus,
  TelegramLibraryAction,
  TelegramLibraryEntry,
  TelegramLoginEvent,
  TelegramSettingsView,
} from "@/api/types";
import { reportError } from "@/store/toasts";

export interface TelegramCollectorStore {
  status: TelegramCollectorStatus | null;
  settings: TelegramSettingsView | null;
  library: TelegramLibraryEntry[];
  login: TelegramLoginEvent | null;
  /** A command is in flight; buttons stay disabled until it answers. */
  busy: boolean;
  failed: unknown;
}

const initial: TelegramCollectorStore = {
  status: null,
  settings: null,
  library: [],
  login: null,
  busy: false,
  failed: null,
};

export const useTelegramCollector = create<TelegramCollectorStore>()(() => ({ ...initial }));

let listening: Promise<Unlisten>[] = [];
let unlisten: Unlisten[] = [];
let generation = 0;

/** Follows the collector's snapshots and the sign-in steps for as long as the module is in use. */
export function followCollector(): void {
  if (listening.length > 0) return;
  const mine = generation;
  const collect = (stop: Unlisten) => {
    if (mine !== generation) stop();
    else unlisten.push(stop);
    return stop;
  };
  listening = [
    onTelegramStatus((status) => useTelegramCollector.setState({ status })).then(collect),
    onTelegramLogin((login) => useTelegramCollector.setState({ login })).then(collect),
  ];
}

export function resetTelegramCollector(): void {
  generation += 1;
  for (const stop of unlisten) stop();
  unlisten = [];
  listening = [];
  useTelegramCollector.setState({ ...initial });
}

async function loadSettings(): Promise<void> {
  useTelegramCollector.setState({ settings: await telegramLoadSettings() });
}

export async function loadCollector(): Promise<void> {
  followCollector();
  try {
    const [status, settings] = await Promise.all([
      telegramCollectorStatus(),
      telegramLoadSettings(),
    ]);
    useTelegramCollector.setState({ status, settings, failed: null });
  } catch (error) {
    useTelegramCollector.setState({ failed: error });
  }
}

export async function loadTelegramLibrary(): Promise<void> {
  try {
    useTelegramCollector.setState({ library: await telegramLibrary() });
  } catch (error) {
    useTelegramCollector.setState({ failed: error });
  }
}

/** Runs one command that answers with the collector's snapshot. */
async function withStatus(
  failureKey: "telegram.collector.changeFailed" | "telegram.account.saveFailed",
  run: () => Promise<TelegramCollectorStatus>,
): Promise<void> {
  useTelegramCollector.setState({ busy: true });
  try {
    const status = await run();
    useTelegramCollector.setState({ status, failed: null });
  } catch (error) {
    reportError(failureKey, error);
  } finally {
    useTelegramCollector.setState({ busy: false });
  }
}

export async function saveApiId(apiId: number): Promise<void> {
  useTelegramCollector.setState({ busy: true });
  try {
    const settings = await telegramSetApiId(apiId);
    useTelegramCollector.setState({ settings, failed: null });
  } catch (error) {
    reportError("telegram.account.saveFailed", error);
  } finally {
    useTelegramCollector.setState({ busy: false });
  }
}

export async function saveApiHash(apiHash: string): Promise<void> {
  useTelegramCollector.setState({ busy: true });
  try {
    const settings = await telegramSetApiHash(apiHash);
    useTelegramCollector.setState({ settings, failed: null });
  } catch (error) {
    reportError("telegram.account.saveFailed", error);
  } finally {
    useTelegramCollector.setState({ busy: false });
  }
}

export async function clearApiHash(): Promise<void> {
  useTelegramCollector.setState({ busy: true });
  try {
    const settings = await telegramClearApiHash();
    useTelegramCollector.setState({ settings, failed: null });
  } catch (error) {
    reportError("telegram.account.saveFailed", error);
  } finally {
    useTelegramCollector.setState({ busy: false });
  }
}

/** Sends one sign-in step; the answer names the next step or the problem. */
async function signInStep(run: () => Promise<TelegramLoginEvent>): Promise<void> {
  useTelegramCollector.setState({ busy: true });
  try {
    const login = await run();
    useTelegramCollector.setState({ login, failed: null });
    if (login.step === "authorized") {
      await loadCollector();
      void loadTelegramLibrary();
    }
  } catch (error) {
    reportError("telegram.login.failed", error);
  } finally {
    useTelegramCollector.setState({ busy: false });
  }
}

export const signInStart = (phone: string) => signInStep(() => telegramLoginStart(phone));
export const signInCode = (code: string) => signInStep(() => telegramLoginCode(code));
export const signInPassword = (password: string) =>
  signInStep(() => telegramLoginPassword(password));

/** Back to the first step: an abandoned or expired attempt leaves nothing behind. */
export function restartLogin(): void {
  useTelegramCollector.setState({ login: null });
}

export async function signOut(): Promise<void> {
  await withStatus("telegram.collector.changeFailed", telegramLogout);
  useTelegramCollector.setState({ login: null });
  await loadSettings();
}

export const startCollection = () =>
  withStatus("telegram.collector.changeFailed", telegramStartCollection);

export const stopCollection = () =>
  withStatus("telegram.collector.changeFailed", telegramStopCollection);

export const pauseCollection = (chat: number | null = null) =>
  withStatus("telegram.collector.changeFailed", () => telegramPauseCollection(chat));

export const resumeCollection = (chat: number | null = null) =>
  withStatus("telegram.collector.changeFailed", () => telegramResumeCollection(chat));

/** Runs one library edit; the answer is the whole file, in order. */
async function withLibrary(run: () => Promise<TelegramLibraryEntry[]>): Promise<void> {
  useTelegramCollector.setState({ busy: true });
  try {
    useTelegramCollector.setState({ library: await run(), failed: null });
  } catch (error) {
    reportError("telegram.library.changeFailed", error);
  } finally {
    useTelegramCollector.setState({ busy: false });
  }
}

export const addLibraryEntry = (reference: string, name: string | null) =>
  withLibrary(() => telegramLibraryAdd(reference, name));

export const setLibraryEnabled = (index: number, action: TelegramLibraryAction) =>
  withLibrary(() => telegramLibrarySetEnabled(index, action));

export const removeLibraryEntry = (index: number) =>
  withLibrary(() => telegramLibraryRemove(index));
