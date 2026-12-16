import type {
  KnowledgeNote,
  KnowledgeNoteInput,
  KnowledgePack,
  KnowledgePackCheck,
  KnowledgePackOutcome,
  KnowledgePackSelection,
  KnowledgeSavedQuery,
  KnowledgeTopic,
  KnowledgeContext,
  KnowledgeFilters,
  KnowledgeIndexStatus,
  KnowledgePage,
  KnowledgeResolvedPeriod,
  KnowledgeSort,
} from "../types";
import { call, on } from "./core";

export const knowledgeStatus = (): Promise<KnowledgeIndexStatus> => call("knowledge_status");

export const knowledgeSearch = (
  query: string,
  filters: KnowledgeFilters,
  sort: KnowledgeSort,
  limit: number,
  offset: number,
): Promise<KnowledgePage> => call("knowledge_search", { query, filters, sort, limit, offset });

export const knowledgeContext = (
  chatId: number,
  msgId: number,
  before: number,
  after: number,
): Promise<KnowledgeContext> => call("knowledge_context", { chatId, msgId, before, after });

export const knowledgeResolvePeriod = (text: string): Promise<KnowledgeResolvedPeriod> =>
  call("knowledge_resolve_period", { text });

export const knowledgeRebuildIndex = (): Promise<KnowledgeIndexStatus> =>
  call("knowledge_rebuild_index");

export const onKnowledgeIndex = (handler: (status: KnowledgeIndexStatus) => void) =>
  on("knowledge:index", handler);

// --- The knowledge base: notes, saved queries, topics and packs -----------------------

/** The notes, newest first, or those `query` finds. */
export const knowledgeNotes = (query: string | null): Promise<KnowledgeNote[]> =>
  call("knowledge_notes", { query });

/** Saves a note; only ever on the person's own action. */
export const knowledgeSaveNote = (note: KnowledgeNoteInput): Promise<KnowledgeNote> =>
  call("knowledge_save_note", { note });

export const knowledgeDeleteNote = (id: string): Promise<boolean> =>
  call("knowledge_delete_note", { id });

export const knowledgeSavedQueries = (): Promise<KnowledgeSavedQuery[]> =>
  call("knowledge_saved_queries");

export const knowledgeSaveQuery = (
  title: string,
  query: string,
  filters: Record<string, unknown>,
): Promise<KnowledgeSavedQuery> => call("knowledge_save_query", { title, query, filters });

export const knowledgeDeleteQuery = (id: string): Promise<boolean> =>
  call("knowledge_delete_query", { id });

export const knowledgeTopics = (): Promise<KnowledgeTopic[]> => call("knowledge_topics");

export const knowledgePacks = (): Promise<KnowledgePack[]> => call("knowledge_packs");

/** Copies whole months into a new pack; the archive is only read. */
export const knowledgePackCreate = (selection: KnowledgePackSelection): Promise<KnowledgePack> =>
  call("knowledge_pack_create", { selection });

/** Moves the months before `beforeMonth` out of the live archive into a pack. */
export const knowledgePackMoveOut = (
  title: string,
  chats: number[],
  beforeMonth: string,
): Promise<KnowledgePackOutcome> => call("knowledge_pack_move_out", { title, chats, beforeMonth });

export const knowledgePackMergeBack = (id: string): Promise<KnowledgePackOutcome> =>
  call("knowledge_pack_merge_back", { id });

export const knowledgePackExport = (id: string, path: string): Promise<string> =>
  call("knowledge_pack_export", { id, path });

export const knowledgePackImport = (path: string): Promise<KnowledgePack> =>
  call("knowledge_pack_import", { path });

export const knowledgePackVerify = (id: string): Promise<KnowledgePackCheck> =>
  call("knowledge_pack_verify", { id });

export const knowledgePackMount = (id: string, mounted: boolean): Promise<KnowledgePack[]> =>
  call("knowledge_pack_mount", { id, mounted });
