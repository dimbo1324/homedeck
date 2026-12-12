import type {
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
