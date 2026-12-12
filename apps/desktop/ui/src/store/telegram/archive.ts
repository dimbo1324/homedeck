// The Telegram module's archive: which one is read, what is in it, and how far its search
// index has come. Read-only: nothing here writes into an archive.
import { create } from "zustand";

import {
  knowledgeRebuildIndex,
  onKnowledgeIndex,
  pickDirectory,
  telegramArchiveStatus,
  telegramSetArchive,
  type Unlisten,
} from "@/api/client";
import type {
  KnowledgeIndexStatus,
  TelegramArchiveChoice,
  TelegramArchiveStatus,
  TelegramChatSummary,
} from "@/api/types";
import { reportError } from "@/store/toasts";

export interface TelegramArchiveState {
  status: TelegramArchiveStatus | null;
  loading: boolean;
  failed: unknown;
  index: KnowledgeIndexStatus | null;
}

/** One empty list for every reader, so a selector that falls back to it stays stable. */
export const NO_CHATS: TelegramChatSummary[] = [];

const initial: TelegramArchiveState = { status: null, loading: false, failed: null, index: null };

export const useTelegramArchive = create<TelegramArchiveState>()(() => ({ ...initial }));

let listening: Promise<Unlisten> | null = null;
let unlisten: Unlisten | null = null;
let generation = 0;

/** Follows the index's progress for as long as the module is in use. */
export function followIndex(): void {
  if (listening) return;
  const mine = generation;
  listening = onKnowledgeIndex((index) => useTelegramArchive.setState({ index })).then((stop) => {
    if (mine !== generation) stop();
    else unlisten = stop;
    return stop;
  });
}

export function resetTelegramArchive(): void {
  generation += 1;
  unlisten?.();
  unlisten = null;
  listening = null;
  useTelegramArchive.setState({ ...initial });
}

export async function loadTelegramArchive(): Promise<void> {
  if (useTelegramArchive.getState().loading) return;
  followIndex();
  useTelegramArchive.setState({ loading: true });
  try {
    useTelegramArchive.setState({ status: await telegramArchiveStatus(), failed: null });
  } catch (error) {
    useTelegramArchive.setState({ failed: error });
  } finally {
    useTelegramArchive.setState({ loading: false });
  }
}

/** Switches the archive that is read. `true` when the switch happened. */
export async function chooseTelegramArchive(choice: TelegramArchiveChoice): Promise<boolean> {
  followIndex();
  try {
    const status = await telegramSetArchive(choice);
    useTelegramArchive.setState({ status, failed: null, index: null });
    return true;
  } catch (error) {
    reportError("telegram.archive.changeFailed", error);
    return false;
  }
}

export async function chooseTelegramFolder(): Promise<boolean> {
  const path = await pickDirectory();
  if (path === null) return false;
  return chooseTelegramArchive({ kind: "path", path });
}

export async function rebuildTelegramIndex(): Promise<void> {
  try {
    useTelegramArchive.setState({ index: await knowledgeRebuildIndex() });
  } catch (error) {
    reportError("telegram.data.rebuildFailed", error);
  }
}
