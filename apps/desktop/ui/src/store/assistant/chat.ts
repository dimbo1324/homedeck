// The assistant's chat: the conversations, the one on screen, and the answer being made. The
// answer's events arrive from another thread of the backend, possibly before the command that
// started it has returned, so a live answer without a run id adopts the first one it hears.
// Text is applied once per animation frame, however fast it comes.
import { create } from "zustand";

import {
  assistantCancel,
  assistantConversation,
  assistantConversations,
  assistantDeleteConversation,
  assistantPseudonyms,
  assistantSend,
  assistantStatus,
  onAssistantEvent,
  onAssistantFinished,
  type Unlisten,
} from "@/api/client";
import type {
  AssistantAnswer,
  AssistantConversation,
  AssistantConversationInfo,
  AssistantEvent,
  AssistantFinished,
  AssistantStatus,
  AssistantToolStep,
  CommandError,
} from "@/api/types";
import { pushToast, reportError } from "@/store/toasts";

export interface LiveAnswer {
  runId: string | null;
  conversationId: string | null;
  question: string;
  text: string;
  steps: AssistantToolStep[];
  working: string | null;
  periodRequired: boolean;
  noTools: boolean;
}

export interface AssistantChatState {
  status: AssistantStatus | null;
  conversations: AssistantConversationInfo[];
  search: string;
  current: AssistantConversation | null;
  /** The names behind the current conversation's pseudonyms, `u1` → `Ana`; this screen only. */
  names: Record<string, string>;
  live: LiveAnswer | null;
  input: string;
  pinnedPeriod: string | null;
  failure: CommandError | null;
  noticeAcknowledged: string[];
}

const initial: AssistantChatState = {
  status: null,
  conversations: [],
  search: "",
  current: null,
  names: {},
  live: null,
  input: "",
  pinnedPeriod: null,
  failure: null,
  noticeAcknowledged: [],
};

export const useAssistantChat = create<AssistantChatState>()(() => ({ ...initial }));

let listening: Promise<[Unlisten, Unlisten]> | null = null;
let unlisteners: [Unlisten, Unlisten] | null = null;
let generation = 0;
let pending = "";
let frame: number | ReturnType<typeof setTimeout> | null = null;

const schedule = (work: () => void) =>
  typeof requestAnimationFrame === "function" ? requestAnimationFrame(work) : setTimeout(work, 16);

function flush(): void {
  if (frame !== null) {
    if (typeof cancelAnimationFrame === "function" && typeof frame === "number") {
      cancelAnimationFrame(frame);
    } else {
      clearTimeout(frame as ReturnType<typeof setTimeout>);
    }
    frame = null;
  }
  if (pending === "") return;
  const text = pending;
  pending = "";
  useAssistantChat.setState((state) =>
    state.live ? { live: { ...state.live, text: state.live.text + text } } : state,
  );
}

function failureOf(error: unknown): CommandError {
  const found = (typeof error === "object" && error !== null ? error : {}) as Partial<CommandError>;
  return {
    message: typeof found.message === "string" ? found.message : String(error),
    ...(typeof found.code === "string" ? { code: found.code } : {}),
  };
}

function mine(event: { run_id: string }): boolean {
  const live = useAssistantChat.getState().live;
  if (!live) return false;
  if (live.runId === null) {
    useAssistantChat.setState({ live: { ...live, runId: event.run_id } });
    return true;
  }
  return live.runId === event.run_id;
}

function onEvent(event: AssistantEvent): void {
  if (!mine(event)) return;
  const patch = (change: (live: LiveAnswer) => Partial<LiveAnswer>) =>
    useAssistantChat.setState((state) =>
      state.live ? { live: { ...state.live, ...change(state.live) } } : state,
    );
  switch (event.kind) {
    case "started":
      patch(() => ({ conversationId: event.conversation_id }));
      break;
    case "delta":
      pending += event.text;
      frame ??= schedule(flush);
      break;
    case "tool_started":
      patch(() => ({ working: event.name }));
      break;
    case "tool":
      patch((live) => ({ steps: [...live.steps, event.step], working: null }));
      break;
    case "period_required":
      patch(() => ({ periodRequired: true }));
      break;
    case "no_tools":
      patch(() => ({ noTools: true }));
      break;
  }
}

function onFinished(event: AssistantFinished): void {
  if (!mine(event)) return;
  flush();
  const live = useAssistantChat.getState().live;
  const answer: AssistantAnswer | null = event.answer;
  const conversationId = answer?.conversation_id ?? live?.conversationId ?? null;
  useAssistantChat.setState({
    live: null,
    failure:
      event.ok || event.cancelled
        ? null
        : failureOf({ message: event.error, code: event.error_code }),
  });
  if (answer?.tools_unsupported) pushToast("info", "assistant.models.toolsRefused");
  void loadConversations();
  if (conversationId !== null) void openConversation(conversationId);
  void refreshStatus();
}

export function followAssistant(): void {
  if (listening) return;
  const mineGeneration = generation;
  listening = Promise.all([onAssistantEvent(onEvent), onAssistantFinished(onFinished)]).then(
    (stops) => {
      if (mineGeneration !== generation) stops.forEach((stop) => stop());
      else unlisteners = stops;
      return stops;
    },
  );
}

export function resetAssistantChat(): void {
  generation += 1;
  unlisteners?.forEach((stop) => stop());
  unlisteners = null;
  listening = null;
  pending = "";
  frame = null;
  useAssistantChat.setState({ ...initial });
}

export async function refreshStatus(): Promise<void> {
  try {
    useAssistantChat.setState({ status: await assistantStatus() });
  } catch (error) {
    reportError("assistant.loading", error);
  }
}

export async function loadConversations(search?: string): Promise<void> {
  const text = search ?? useAssistantChat.getState().search;
  try {
    const list = await assistantConversations(text.trim() === "" ? null : text.trim());
    useAssistantChat.setState({ conversations: list });
  } catch (error) {
    reportError("assistant.conversations", error);
  }
}

export async function loadAssistant(): Promise<void> {
  followAssistant();
  await Promise.all([refreshStatus(), loadConversations()]);
}

export function setSearch(search: string): void {
  useAssistantChat.setState({ search });
  void loadConversations(search);
}

export async function openConversation(id: string): Promise<void> {
  try {
    const [conversation, pseudonyms] = await Promise.all([
      assistantConversation(id),
      assistantPseudonyms(id).catch(() => []),
    ]);
    const names = Object.fromEntries(pseudonyms.map((entry) => [entry.alias, entry.name]));
    useAssistantChat.setState({ current: conversation, names, failure: null });
  } catch (error) {
    reportError("assistant.conversations", error);
  }
}

export function startNewConversation(): void {
  if (useAssistantChat.getState().live) return;
  useAssistantChat.setState({ current: null, names: {}, failure: null, input: "" });
}

export async function deleteConversation(id: string): Promise<void> {
  try {
    await assistantDeleteConversation(id);
    if (useAssistantChat.getState().current?.id === id)
      useAssistantChat.setState({ current: null });
    pushToast("success", "assistant.conversations.deleted");
    await loadConversations();
  } catch (error) {
    reportError("assistant.conversations", error);
  }
}

export function setInput(input: string): void {
  useAssistantChat.setState({ input });
}

export function pinPeriod(period: string | null): void {
  const text = period?.trim() ?? "";
  useAssistantChat.setState({ pinnedPeriod: text === "" ? null : text });
}

export function acknowledgeNotice(profileId: string): void {
  useAssistantChat.setState((state) => ({
    noticeAcknowledged: [...state.noticeAcknowledged, profileId],
  }));
}

/** Sends `text`, or what is in the box. The question appears at once; the answer follows. */
export async function sendQuestion(text?: string): Promise<void> {
  const state = useAssistantChat.getState();
  if (state.live) return;
  const question = (text ?? state.input).trim();
  if (question === "") return;
  useAssistantChat.setState({
    live: {
      runId: null,
      conversationId: state.current?.id ?? null,
      question,
      text: "",
      steps: [],
      working: null,
      periodRequired: false,
      noTools: false,
    },
    failure: null,
    input: "",
  });
  try {
    const runId = await assistantSend(question, state.current?.id ?? null, state.pinnedPeriod);
    useAssistantChat.setState((now) =>
      now.live && now.live.runId === null ? { live: { ...now.live, runId } } : now,
    );
  } catch (error) {
    useAssistantChat.setState({ live: null, failure: failureOf(error), input: question });
  }
}

export async function stopAnswer(): Promise<void> {
  const runId = useAssistantChat.getState().live?.runId;
  if (!runId) return;
  try {
    await assistantCancel(runId);
  } catch (error) {
    reportError("assistant.chat.stop", error);
  }
}
