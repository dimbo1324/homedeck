// The search slide's state. A request is sent 250 ms after the last keystroke, and an answer
// to a request that is no longer the latest is dropped, so a slow answer to an old query can
// never replace the one the person is looking at.
import { create } from "zustand";

import { knowledgeContext, knowledgeResolvePeriod, knowledgeSearch } from "@/api/client";
import type {
  CommandError,
  KnowledgeContext,
  KnowledgeFilters,
  KnowledgeHit,
  KnowledgePage,
  KnowledgeResolvedPeriod,
  KnowledgeSort,
} from "@/api/types";
import { queryErrorPosition, searchTerms } from "@/lib/telegram/highlight";
import { type PeriodChoiceId, periodText } from "@/lib/telegram/period";
import { reportError } from "@/store/toasts";

export const SEARCH_DELAY_MS = 250;
export const PAGE_SIZE = 50;
const CONTEXT_SIDE = 3;

export interface SearchProblem {
  code: string | null;
  message: string;
  /** The character of the query the backend points at, counted from 1. */
  position: number | null;
}

export interface ContextView {
  hit: KnowledgeHit;
  data: KnowledgeContext | null;
  loading: boolean;
  failed: boolean;
}

export interface TelegramSearchState {
  text: string;
  chat: string | null;
  periodChoice: PeriodChoiceId;
  customPeriod: string;
  periodPreview: KnowledgeResolvedPeriod | null;
  periodRefused: boolean;
  /** A custom period was typed and the backend has not yet said whether it understands it. */
  periodPending: boolean;
  sort: KnowledgeSort;
  links: boolean;
  media: boolean;
  replies: boolean;
  deleted: boolean;
  searching: boolean;
  hits: KnowledgeHit[];
  page: KnowledgePage | null;
  /** The words to emphasise: those of the query that produced `page`. */
  terms: string[];
  problem: SearchProblem | null;
  context: ContextView | null;
}

const initial: TelegramSearchState = {
  text: "",
  chat: null,
  periodChoice: "any",
  customPeriod: "",
  periodPreview: null,
  periodRefused: false,
  periodPending: false,
  sort: "newest",
  links: false,
  media: false,
  replies: false,
  deleted: false,
  searching: false,
  hits: [],
  page: null,
  terms: [],
  problem: null,
  context: null,
};

export const useTelegramSearch = create<TelegramSearchState>()(() => ({ ...initial }));

let timer: ReturnType<typeof setTimeout> | null = null;
let periodTimer: ReturnType<typeof setTimeout> | null = null;
let sequence = 0;
let periodSequence = 0;
let contextSequence = 0;

export function resetTelegramSearch(): void {
  if (timer) clearTimeout(timer);
  if (periodTimer) clearTimeout(periodTimer);
  timer = null;
  periodTimer = null;
  sequence += 1;
  periodSequence += 1;
  contextSequence += 1;
  useTelegramSearch.setState({ ...initial });
}

function problemOf(error: unknown): SearchProblem {
  const failure = (
    typeof error === "object" && error !== null ? error : {}
  ) as Partial<CommandError>;
  const message = typeof failure.message === "string" ? failure.message : String(error);
  return {
    code: typeof failure.code === "string" ? failure.code : null,
    message,
    position: failure.code === "query_invalid" ? queryErrorPosition(message) : null,
  };
}

export function filtersOf(state: TelegramSearchState): KnowledgeFilters {
  return {
    chat: state.chat,
    period: periodText(state.periodChoice, state.customPeriod),
    links: state.links,
    media: state.media,
    replies: state.replies,
    deleted: state.deleted,
  };
}

function hasAnything(state: TelegramSearchState): boolean {
  const filters = filtersOf(state);
  return (
    state.text.trim() !== "" ||
    filters.chat !== null ||
    filters.period !== null ||
    filters.links ||
    filters.media ||
    filters.replies ||
    filters.deleted
  );
}

/** Sends the search now; `append` asks for the next page of the same one. */
export async function runSearch(append = false): Promise<void> {
  if (timer) clearTimeout(timer);
  timer = null;
  const state = useTelegramSearch.getState();
  const mine = ++sequence;
  const periodBlocked =
    state.periodChoice === "custom" && (state.periodRefused || state.periodPending);
  if (!hasAnything(state) || periodBlocked) {
    useTelegramSearch.setState({
      searching: false,
      hits: [],
      page: null,
      terms: [],
      problem: null,
    });
    return;
  }
  useTelegramSearch.setState({ searching: true });
  try {
    const page = await knowledgeSearch(
      state.text,
      filtersOf(state),
      state.sort,
      PAGE_SIZE,
      append ? state.hits.length : 0,
    );
    if (mine !== sequence) return;
    useTelegramSearch.setState({
      searching: false,
      page,
      hits: append ? [...state.hits, ...page.hits] : page.hits,
      terms: searchTerms(state.text),
      problem: null,
    });
  } catch (error) {
    if (mine !== sequence) return;
    useTelegramSearch.setState({
      searching: false,
      hits: [],
      page: null,
      terms: [],
      problem: problemOf(error),
    });
  }
}

export function scheduleSearch(): void {
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => void runSearch(), SEARCH_DELAY_MS);
}

/** Changes what is searched for, and sends the search after the delay. */
export function setSearch(change: Partial<TelegramSearchState>): void {
  useTelegramSearch.setState(change);
  scheduleSearch();
}

export function setCustomPeriod(text: string): void {
  const typed = text.trim() !== "";
  useTelegramSearch.setState({
    customPeriod: text,
    periodPreview: null,
    periodRefused: false,
    periodPending: typed,
  });
  if (periodTimer) clearTimeout(periodTimer);
  const mine = ++periodSequence;
  if (!typed) {
    scheduleSearch();
    return;
  }
  periodTimer = setTimeout(() => {
    void knowledgeResolvePeriod(text).then(
      (resolved) => {
        if (mine !== periodSequence) return;
        useTelegramSearch.setState({
          periodPreview: resolved,
          periodRefused: false,
          periodPending: false,
        });
        scheduleSearch();
      },
      () => {
        if (mine !== periodSequence) return;
        useTelegramSearch.setState({
          periodPreview: null,
          periodRefused: true,
          periodPending: false,
        });
        scheduleSearch();
      },
    );
  }, SEARCH_DELAY_MS);
}

export async function openContext(hit: KnowledgeHit): Promise<void> {
  const mine = ++contextSequence;
  useTelegramSearch.setState({ context: { hit, data: null, loading: true, failed: false } });
  try {
    const data = await knowledgeContext(hit.chat_id, hit.msg_id, CONTEXT_SIDE, CONTEXT_SIDE);
    if (mine !== contextSequence) return;
    useTelegramSearch.setState({ context: { hit, data, loading: false, failed: false } });
  } catch (error) {
    if (mine !== contextSequence) return;
    useTelegramSearch.setState({ context: { hit, data: null, loading: false, failed: true } });
    reportError("telegram.search.contextFailed", error);
  }
}

export function closeContext(): void {
  contextSequence += 1;
  useTelegramSearch.setState({ context: null });
}
