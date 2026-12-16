// Mirrors of the search payloads (`dto/knowledge.rs`). snake_case, as serde writes. A hit's
// text was written by a stranger and is shown as plain text only.

export type KnowledgeIndexState = "idle" | "building" | "ready" | "partial" | "error";

/** The `knowledge:index` event and the answer of `knowledge_status`. */
export interface KnowledgeIndexStatus {
  state: KnowledgeIndexState;
  indexed: number;
  total: number;
  postponed: number;
  error_code: string | null;
}

export type KnowledgeSort = "newest" | "oldest" | "relevance";

export interface KnowledgeFilters {
  chat: string | null;
  period: string | null;
  links: boolean;
  media: boolean;
  replies: boolean;
  deleted: boolean;
}

export interface KnowledgeHit {
  chat_id: number;
  chat_title: string;
  msg_id: number;
  /** UTC seconds. */
  date: number;
  text: string;
  edited: boolean;
  deleted: boolean;
  reply_to: number | null;
  media_type: string | null;
  /** Null for the demo archive, whose messages are not in Telegram. */
  link: string | null;
}

export interface KnowledgePage {
  hits: KnowledgeHit[];
  total: number;
  total_is_exact: boolean;
  searched_only_newest: number | null;
  periods: string[];
  index: KnowledgeIndexStatus;
}

export interface KnowledgeContextMessage {
  msg_id: number;
  date: number;
  text: string;
  edited: boolean;
  deleted: boolean;
  reply_to: number | null;
  is_target: boolean;
}

export interface KnowledgeContext {
  chat_id: number;
  chat_title: string;
  messages: KnowledgeContextMessage[];
}

export interface KnowledgeResolvedPeriod {
  since: number;
  until: number;
  time_zone: string;
  label: string;
  source: string;
}

// --- The knowledge base (stage T4) ---------------------------------------------------

export interface KnowledgeSource {
  chat_id: number;
  msg_id: number;
}

export interface KnowledgeNote {
  id: string;
  pack_id: string;
  title: string;
  /** Markdown, shown through the safe renderer only. */
  body: string;
  tags: string[];
  valid_from: number | null;
  valid_to: number | null;
  origin: "manual" | "assistant";
  conversation_id: string | null;
  created_at: number;
  updated_at: number;
  sources: KnowledgeSource[];
  outdated: boolean;
}

/** A note to create (`id` null) or replace. */
export interface KnowledgeNoteInput {
  id: string | null;
  title: string;
  body: string;
  tags: string[];
  valid_from: number | null;
  valid_to: number | null;
  sources: KnowledgeSource[];
  conversation_id: string | null;
  from_assistant: boolean;
}

export interface KnowledgeSavedQuery {
  id: string;
  title: string;
  query: string;
  filters: Record<string, unknown>;
  created_at: number;
}

export interface KnowledgeTopic {
  id: string;
  title: string;
  messages: number;
}

export interface KnowledgePack {
  id: string;
  title: string;
  created_at: number;
  since: number;
  /** Exclusive. */
  until: number;
  chats: { chat_id: number; title: string }[];
  records: number;
  bytes: number;
  mounted: boolean;
  path: string;
}

export interface KnowledgePackCheck {
  matched: number;
  changed: string[];
  missing: string[];
  unlisted: string[];
}

export interface KnowledgePackSelection {
  title: string;
  /** Empty means every chat. */
  chats: number[];
  /** `YYYY-MM`, both ends included. */
  since_month: string | null;
  until_month: string | null;
}

export interface KnowledgePackOutcome {
  pack: KnowledgePack;
  changed: number;
}
