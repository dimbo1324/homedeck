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
