// The knowledge base: the user's notes, saved queries, the topics of the index and the
// knowledge packs. Notes are written only on the person's own action; a draft the assistant
// proposed stays a draft until it is saved here.
import { create } from "zustand";

import {
  knowledgeDeleteNote,
  knowledgeDeleteQuery,
  knowledgeNotes,
  knowledgePackCreate,
  knowledgePackExport,
  knowledgePackImport,
  knowledgePackMergeBack,
  knowledgePackMount,
  knowledgePackMoveOut,
  knowledgePacks,
  knowledgePackVerify,
  knowledgeSavedQueries,
  knowledgeSaveNote,
  knowledgeTopics,
  pickPackDestination,
  pickPackSource,
} from "@/api/client";
import type {
  KnowledgeNote,
  KnowledgeNoteInput,
  KnowledgePack,
  KnowledgePackCheck,
  KnowledgePackSelection,
  KnowledgeSavedQuery,
  KnowledgeTopic,
} from "@/api/types";
import type { TranslationKey } from "@/i18n/translate";
import { usePreferences } from "@/store/preferences";
import { loadTelegramArchive } from "@/store/telegram/archive";
import { runSearch, setSearch } from "@/store/telegram/search";
import { pushToast, reportError } from "@/store/toasts";

export interface KnowledgeState {
  busy: boolean;
  notes: KnowledgeNote[];
  noteQuery: string;
  /** The note being written or edited; `null` when no editor is open. */
  draft: KnowledgeNoteInput | null;
  queries: KnowledgeSavedQuery[];
  topics: KnowledgeTopic[];
  packs: KnowledgePack[];
  checked: { id: string; report: KnowledgePackCheck } | null;
}

const initial: KnowledgeState = {
  busy: false,
  notes: [],
  noteQuery: "",
  draft: null,
  queries: [],
  topics: [],
  packs: [],
  checked: null,
};

export const useKnowledge = create<KnowledgeState>()(() => ({ ...initial }));

export function resetKnowledge(): void {
  useKnowledge.setState({ ...initial });
}

export const EMPTY_NOTE: KnowledgeNoteInput = {
  id: null,
  title: "",
  body: "",
  tags: [],
  valid_from: null,
  valid_to: null,
  sources: [],
  conversation_id: null,
  from_assistant: false,
};

async function busy<T>(failureKey: TranslationKey, run: () => Promise<T>): Promise<T | null> {
  useKnowledge.setState({ busy: true });
  try {
    return await run();
  } catch (error) {
    reportError(failureKey, error);
    return null;
  } finally {
    useKnowledge.setState({ busy: false });
  }
}

export async function loadNotes(): Promise<void> {
  const query = useKnowledge.getState().noteQuery.trim();
  const notes = await busy("knowledge.notes.failed", () => knowledgeNotes(query || null));
  if (notes !== null) useKnowledge.setState({ notes });
}

export async function loadKnowledge(): Promise<void> {
  const [notes, queries, topics] = await Promise.all([
    busy("knowledge.notes.failed", () => knowledgeNotes(null)),
    busy("knowledge.queries.failed", knowledgeSavedQueries),
    busy("knowledge.topics.failed", knowledgeTopics),
  ]);
  useKnowledge.setState((state) => ({
    notes: notes ?? state.notes,
    queries: queries ?? state.queries,
    topics: topics ?? state.topics,
  }));
}

export function editNote(note: KnowledgeNote | null): void {
  useKnowledge.setState({
    draft:
      note === null
        ? { ...EMPTY_NOTE }
        : {
            id: note.id,
            title: note.title,
            body: note.body,
            tags: note.tags,
            valid_from: note.valid_from,
            valid_to: note.valid_to,
            sources: note.sources,
            conversation_id: note.conversation_id,
            from_assistant: note.origin === "assistant",
          },
  });
}

/** Opens the editor on a draft that came from an answer of the assistant. */
export function draftFromAnswer(draft: KnowledgeNoteInput): void {
  useKnowledge.setState({ draft: { ...draft, from_assistant: true } });
}

export function closeEditor(): void {
  useKnowledge.setState({ draft: null });
}

export async function saveDraft(draft: KnowledgeNoteInput): Promise<boolean> {
  const saved = await busy("knowledge.notes.saveFailed", () => knowledgeSaveNote(draft));
  if (saved === null) return false;
  useKnowledge.setState({ draft: null });
  pushToast("success", "knowledge.notes.saved");
  await loadNotes();
  return true;
}

export async function deleteNote(id: string): Promise<void> {
  if ((await busy("knowledge.notes.deleteFailed", () => knowledgeDeleteNote(id))) !== null) {
    await loadNotes();
  }
}

export async function deleteQuery(id: string): Promise<void> {
  if ((await busy("knowledge.queries.failed", () => knowledgeDeleteQuery(id))) !== null) {
    useKnowledge.setState((state) => ({ queries: state.queries.filter((item) => item.id !== id) }));
  }
}

/** Opens the Telegram module's search on a query. */
export function openSearch(query: string): void {
  setSearch({ text: query });
  usePreferences.getState().navigate("telegram", "search");
  void runSearch();
}

/** The demo archive holds no packs; that is a state, not a failure worth a notice. */
const NO_PACKS_HERE = "not_an_archive";

export async function loadPacks(): Promise<void> {
  try {
    useKnowledge.setState({ packs: await knowledgePacks() });
  } catch (error) {
    useKnowledge.setState({ packs: [] });
    const code = (error as { code?: unknown } | null)?.code;
    if (code !== NO_PACKS_HERE) reportError("knowledge.packs.failed", error);
  }
}

export async function mountPack(id: string, mounted: boolean): Promise<void> {
  const packs = await busy("knowledge.packs.failed", () => knowledgePackMount(id, mounted));
  if (packs !== null) useKnowledge.setState({ packs });
}

export async function createPack(selection: KnowledgePackSelection): Promise<boolean> {
  const created = await busy("knowledge.packs.failed", () => knowledgePackCreate(selection));
  if (created === null) return false;
  pushToast("success", "knowledge.packs.created", { params: { title: created.title } });
  await loadPacks();
  return true;
}

export async function moveOut(
  title: string,
  chats: number[],
  beforeMonth: string,
): Promise<boolean> {
  const done = await busy("knowledge.packs.failed", () =>
    knowledgePackMoveOut(title, chats, beforeMonth),
  );
  if (done === null) return false;
  pushToast("success", "knowledge.packs.movedOut", { params: { parts: done.changed } });
  await Promise.all([loadPacks(), loadTelegramArchive()]);
  return true;
}

export async function mergeBack(id: string): Promise<void> {
  const done = await busy("knowledge.packs.failed", () => knowledgePackMergeBack(id));
  if (done === null) return;
  pushToast("success", "knowledge.packs.merged", { params: { records: done.changed } });
  await loadTelegramArchive();
}

export async function verifyPack(id: string): Promise<void> {
  const report = await busy("knowledge.packs.failed", () => knowledgePackVerify(id));
  if (report !== null) useKnowledge.setState({ checked: { id, report } });
}

export async function exportPack(pack: KnowledgePack): Promise<void> {
  const target = await pickPackDestination(`${pack.id}.zip`);
  if (target === null) return;
  const written = await busy("knowledge.packs.failed", () => knowledgePackExport(pack.id, target));
  if (written !== null) pushToast("success", "knowledge.packs.exported", { detail: written });
}

export async function importPack(): Promise<void> {
  const source = await pickPackSource();
  if (source === null) return;
  const imported = await busy("knowledge.packs.failed", () => knowledgePackImport(source));
  if (imported === null) return;
  pushToast("success", "knowledge.packs.imported", { params: { title: imported.title } });
  await loadPacks();
}
