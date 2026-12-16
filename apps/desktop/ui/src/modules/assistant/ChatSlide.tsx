import {
  BookmarkPlus,
  Bot,
  Cloud,
  Home,
  MessagesSquare,
  Plus,
  Send,
  Square,
  Trash2,
} from "lucide-react";
import { type KeyboardEvent, useEffect, useRef, useState } from "react";

import type { AssistantProfileView, AssistantTurn, KnowledgeNoteInput } from "@/api/types";
import { useT } from "@/i18n/useT";
import { describeCommandError } from "@/lib/commandErrors";
import { cn } from "@/lib/cn";
import { useSlideActive } from "@/modules/slideContext";
import {
  acknowledgeNotice,
  deleteConversation,
  loadAssistant,
  openConversation,
  pinPeriod,
  sendQuestion,
  setInput,
  setSearch,
  startNewConversation,
  stopAnswer,
  useAssistantChat,
} from "@/store/assistant/chat";
import { draftFromAnswer, EMPTY_NOTE } from "@/store/knowledge";
import { navigate } from "@/store/navigation";
import {
  chooseTelegramArchive,
  loadTelegramArchive,
  useTelegramArchive,
} from "@/store/telegram/archive";
import { Badge, Callout, EmptyState } from "@/ui/layout";
import { HelpHint } from "@/ui/HelpHint";

import { AnswerView, type SourceKey, Steps } from "./AnswerView";
import { OpenNoteEditor } from "./NoteEditor";
import { SentLogDialog } from "./SentLogDialog";
import { SourcePanel } from "./SourcePanel";

const QUICK = [
  { label: "assistant.period.day", text: "assistant.period.day.text" },
  { label: "assistant.period.week", text: "assistant.period.week.text" },
  { label: "assistant.period.month", text: "assistant.period.month.text" },
] as const;

function Where({ profile }: { profile: AssistantProfileView }) {
  const t = useT();
  if (profile.kind === "demo") {
    return (
      <Badge tone="success">
        <Home className="mr-1 inline size-3" aria-hidden />
        {t("assistant.chat.demo")}
      </Badge>
    );
  }
  if (!profile.cloud) {
    return (
      <Badge tone="success">
        <Home className="mr-1 inline size-3" aria-hidden />
        {t("assistant.chat.local")}
      </Badge>
    );
  }
  return (
    <Badge tone="warning">
      <Cloud className="mr-1 inline size-3" aria-hidden />
      {t("assistant.chat.cloud", { host: profile.host ?? "?" })}
    </Badge>
  );
}

/** The title a note drafted from an answer gets: the question it answered, cut short. */
const DRAFT_TITLE_CHARS = 80;

function draftOf(
  turn: AssistantTurn,
  question: string,
  conversationId: string,
): KnowledgeNoteInput {
  const title = question.trim().replace(/\s+/g, " ");
  return {
    ...EMPTY_NOTE,
    title: title.length > DRAFT_TITLE_CHARS ? `${title.slice(0, DRAFT_TITLE_CHARS - 1)}…` : title,
    body: turn.text,
    sources: turn.citations
      .filter((citation) => citation.verified)
      .map((citation) => ({ chat_id: citation.chat_id, msg_id: citation.msg_id })),
    conversation_id: conversationId,
  };
}

function Turn({
  turn,
  question,
  conversationId,
  onOpenSource,
}: {
  turn: AssistantTurn;
  /** The user's question this answer follows. */
  question: string;
  conversationId: string;
  onOpenSource(source: SourceKey): void;
}) {
  const t = useT();
  const names = useAssistantChat((state) => state.names);
  if (turn.role === "user") {
    return (
      <div className="ml-auto max-w-[85%] rounded-[var(--radius-md)] bg-accent-soft px-3 py-2 text-[length:var(--text-sm)]">
        <p className="mb-0.5 text-[length:var(--text-xs)] text-fg-3">{t("assistant.chat.you")}</p>
        <p className="whitespace-pre-wrap break-words">{turn.text}</p>
      </div>
    );
  }
  return (
    <div className="flex max-w-[95%] flex-col gap-2 rounded-[var(--radius-md)] border border-line px-3 py-2">
      <p className="text-[length:var(--text-xs)] text-fg-3">{t("assistant.chat.assistant")}</p>
      <Steps steps={turn.steps} />
      <AnswerView
        text={turn.text}
        citations={turn.citations}
        names={names}
        onOpenSource={onOpenSource}
      />
      {turn.cancelled && (
        <p className="text-[length:var(--text-xs)] text-fg-3">{t("assistant.chat.stopped")}</p>
      )}
      {!turn.cancelled && turn.text.trim() !== "" && (
        <div>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => draftFromAnswer(draftOf(turn, question, conversationId))}
          >
            <BookmarkPlus className="size-3.5" aria-hidden />
            {t("assistant.chat.saveToKnowledge")}
          </button>
        </div>
      )}
      {(turn.input_tokens !== null || turn.output_tokens !== null) && (
        <p className="num text-[length:var(--text-xs)] text-fg-3">
          {t("assistant.chat.tokens", {
            input: turn.input_tokens ?? 0,
            output: turn.output_tokens ?? 0,
          })}
        </p>
      )}
    </div>
  );
}

export function ChatSlide() {
  const t = useT();
  const active = useSlideActive();
  const state = useAssistantChat();
  const archive = useTelegramArchive((entry) => entry.status);
  const input = useRef<HTMLTextAreaElement | null>(null);
  const end = useRef<HTMLDivElement | null>(null);
  const [source, setSource] = useState<SourceKey | null>(null);
  const [sentOpen, setSentOpen] = useState(false);
  const [customPeriod, setCustomPeriod] = useState("");
  const { status, current, live, failure, conversations } = state;

  useEffect(() => {
    if (!active) return;
    void loadAssistant();
    void loadTelegramArchive();
  }, [active]);

  useEffect(() => {
    if (!active) return;
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape" && useAssistantChat.getState().live) {
        event.preventDefault();
        void stopAnswer();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active]);

  const turnCount = (current?.turns.length ?? 0) + (live ? 1 : 0);
  useEffect(() => {
    end.current?.scrollIntoView?.({ block: "end" });
  }, [turnCount, live?.text]);

  const profile = status?.profiles.find((entry) => entry.id === status.active_profile) ?? null;
  const noArchive = archive !== null && archive.chats.length === 0;
  const blocker = (() => {
    if (!status || !profile) return null;
    if (profile.kind !== "demo" && !status.enabled) return "disabled" as const;
    if (profile.key_required && !profile.key_stored) return "noKey" as const;
    if (profile.kind !== "demo" && profile.model.trim() === "") return "noModel" as const;
    return null;
  })();

  const lastTurn = current?.turns.at(-1);
  const askingPeriod = !live && lastTurn?.role === "assistant" && lastTurn.period_required;
  const showNotice =
    profile?.cloud === true &&
    !state.noticeAcknowledged.includes(profile.id) &&
    (current?.turns.length ?? 0) === 0;

  const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      void sendQuestion();
    }
  };

  const openModels = () => navigate("assistant", "models");

  return (
    <div className="grid min-h-[480px] grid-cols-[14rem_1fr] gap-3" data-testid="assistant-chat">
      <aside className="flex min-w-0 flex-col gap-2" aria-label={t("assistant.conversations")}>
        <button
          type="button"
          className="btn btn-primary"
          onClick={startNewConversation}
          disabled={live !== null}
        >
          <Plus className="size-3.5" aria-hidden />
          {t("assistant.conversations.new")}
        </button>
        <input
          type="search"
          className="input"
          value={state.search}
          placeholder={t("assistant.conversations.search")}
          aria-label={t("assistant.conversations.search")}
          onChange={(event) => setSearch(event.target.value)}
        />
        <ul className="flex flex-col gap-1">
          {conversations.length === 0 && (
            <li className="text-[length:var(--text-xs)] text-fg-3">
              {t("assistant.conversations.none")}
            </li>
          )}
          {conversations.map((conversation) => (
            <li key={conversation.id} className="flex items-center gap-1">
              <button
                type="button"
                className={cn(
                  "btn btn-ghost flex-1 justify-start truncate",
                  current?.id === conversation.id && "bg-accent-soft",
                )}
                aria-current={current?.id === conversation.id}
                disabled={live !== null}
                onClick={() => void openConversation(conversation.id)}
              >
                <span className="truncate">{conversation.title}</span>
              </button>
              <button
                type="button"
                className="btn btn-ghost btn-sm btn-icon"
                aria-label={`${t("assistant.conversations.delete")}: ${conversation.title}`}
                title={t("assistant.conversations.delete")}
                disabled={live !== null}
                onClick={() => {
                  if (
                    window.confirm(
                      t("assistant.conversations.deleteConfirm", { title: conversation.title }),
                    )
                  ) {
                    void deleteConversation(conversation.id);
                  }
                }}
              >
                <Trash2 className="size-3.5" aria-hidden />
              </button>
            </li>
          ))}
        </ul>
      </aside>

      <section className="flex min-w-0 flex-col gap-3">
        <header className="flex flex-wrap items-center gap-2">
          <span className="text-[length:var(--text-sm)] text-fg-3">
            {t("assistant.chat.profile")}
          </span>
          <span className="font-medium">{profile?.display_name ?? ""}</span>
          {profile && <Where profile={profile} />}
          <HelpHint topic="slide.assistant.chat" about={t("assistant.slide.chat")} />
          {current && (
            <button type="button" className="btn btn-sm ml-auto" onClick={() => setSentOpen(true)}>
              {t("assistant.sent.button")}
            </button>
          )}
        </header>

        {blocker === "disabled" && (
          <EmptyState
            icon={Bot}
            title={t("assistant.empty.disabled.title")}
            text={t("assistant.empty.disabled.text")}
            action={
              <button type="button" className="btn btn-primary" onClick={openModels}>
                {t("assistant.empty.disabled.action")}
              </button>
            }
          />
        )}
        {blocker === "noKey" && profile && (
          <EmptyState
            icon={Bot}
            title={t("assistant.empty.noKey.title", { name: profile.display_name })}
            text={t("assistant.empty.noKey.text")}
            action={
              <button type="button" className="btn btn-primary" onClick={openModels}>
                {t("assistant.empty.noKey.action")}
              </button>
            }
          />
        )}
        {blocker === "noModel" && profile && (
          <EmptyState
            icon={Bot}
            title={t("assistant.empty.noModel.title", { name: profile.display_name })}
            text={t("assistant.empty.noModel.text")}
            action={
              <button type="button" className="btn btn-primary" onClick={openModels}>
                {t("assistant.empty.noKey.action")}
              </button>
            }
          />
        )}
        {blocker === null && noArchive && (
          <EmptyState
            icon={MessagesSquare}
            title={t("assistant.empty.noArchive.title")}
            text={t("assistant.empty.noArchive.text")}
            action={
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => void chooseTelegramArchive({ kind: "demo" })}
              >
                {t("assistant.empty.noArchive.action")}
              </button>
            }
          />
        )}

        {blocker === null && !noArchive && (
          <>
            {showNotice && profile && (
              <Callout tone="warning">
                <span>{t("assistant.chat.cloudNotice", { host: profile.host ?? "?" })}</span>{" "}
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => acknowledgeNotice(profile.id)}
                >
                  {t("assistant.chat.cloudNotice.ok")}
                </button>
              </Callout>
            )}
            <div
              className="flex min-h-[260px] flex-1 flex-col gap-3 overflow-y-auto"
              aria-live="polite"
              data-testid="assistant-thread"
            >
              {!current && !live && (
                <p className="m-auto text-[length:var(--text-sm)] text-fg-3">
                  {t("assistant.chat.empty")}
                </p>
              )}
              {current?.turns.map((turn, at) => (
                <Turn
                  key={turn.seq}
                  turn={turn}
                  question={current.turns[at - 1]?.text ?? ""}
                  conversationId={current.id}
                  onOpenSource={setSource}
                />
              ))}
              {live && (
                <>
                  {(current === null ||
                    current.id !== live.conversationId ||
                    current.turns.at(-1)?.role !== "user") && (
                    <div className="ml-auto max-w-[85%] rounded-[var(--radius-md)] bg-accent-soft px-3 py-2 text-[length:var(--text-sm)]">
                      <p className="mb-0.5 text-[length:var(--text-xs)] text-fg-3">
                        {t("assistant.chat.you")}
                      </p>
                      <p className="whitespace-pre-wrap break-words">{live.question}</p>
                    </div>
                  )}
                  <div
                    className="flex max-w-[95%] flex-col gap-2 rounded-[var(--radius-md)] border border-line px-3 py-2"
                    data-testid="assistant-live"
                  >
                    <p className="text-[length:var(--text-xs)] text-fg-3">
                      {t("assistant.chat.working")}
                    </p>
                    <Steps steps={live.steps} />
                    {live.text !== "" && <AnswerView text={live.text} onOpenSource={setSource} />}
                  </div>
                </>
              )}
              {failure && <Callout tone="danger">{describeCommandError(t, failure)}</Callout>}
              <div ref={end} />
            </div>

            {askingPeriod && (
              <div
                className="flex flex-wrap items-center gap-2"
                data-testid="assistant-period-buttons"
              >
                <span className="text-[length:var(--text-sm)] text-fg-2">
                  {t("assistant.period.ask")}
                </span>
                {QUICK.map((choice) => (
                  <button
                    key={choice.label}
                    type="button"
                    className="btn btn-sm"
                    onClick={() => void sendQuestion(t(choice.text))}
                  >
                    {t(choice.label)}
                  </button>
                ))}
                <input
                  className="input h-8 w-56"
                  value={customPeriod}
                  placeholder={t("assistant.period.custom")}
                  aria-label={t("assistant.period.pick")}
                  onChange={(event) => setCustomPeriod(event.target.value)}
                />
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={customPeriod.trim() === ""}
                  onClick={() => void sendQuestion(customPeriod)}
                >
                  {t("assistant.period.apply")}
                </button>
              </div>
            )}

            <div className="flex flex-col gap-2">
              <div className="flex flex-wrap items-center gap-2 text-[length:var(--text-xs)] text-fg-3">
                <label htmlFor="assistant-period">{t("assistant.period.label")}</label>
                <select
                  id="assistant-period"
                  className="input h-8 w-auto"
                  value={
                    state.pinnedPeriod === null
                      ? ""
                      : QUICK.some((choice) => t(choice.text) === state.pinnedPeriod)
                        ? state.pinnedPeriod
                        : "custom"
                  }
                  onChange={(event) => {
                    const value = event.target.value;
                    if (value === "custom")
                      pinPeriod(customPeriod || t("assistant.period.week.text"));
                    else pinPeriod(value === "" ? null : value);
                  }}
                >
                  <option value="">{t("assistant.period.auto")}</option>
                  {QUICK.map((choice) => (
                    <option key={choice.label} value={t(choice.text)}>
                      {t(choice.label)}
                    </option>
                  ))}
                  <option value="custom">{t("assistant.period.pick")}</option>
                </select>
                {state.pinnedPeriod !== null && (
                  <span
                    className="rounded-[var(--radius-xs)] bg-accent-soft px-1.5 py-0.5 text-accent"
                    data-testid="assistant-pinned"
                  >
                    {t("assistant.period.pinned", { value: state.pinnedPeriod })}
                    <button
                      type="button"
                      className="ml-1 underline"
                      onClick={() => pinPeriod(null)}
                    >
                      {t("assistant.period.clear")}
                    </button>
                  </span>
                )}
                <span className="ml-auto">{t("assistant.chat.hint")}</span>
              </div>
              <div className="flex items-end gap-2">
                <textarea
                  ref={input}
                  className="input min-h-[2.5rem] flex-1 resize-y"
                  rows={2}
                  value={state.input}
                  placeholder={t("assistant.chat.placeholder")}
                  aria-label={t("assistant.chat.label")}
                  onChange={(event) => setInput(event.target.value)}
                  onKeyDown={onKeyDown}
                />
                {live ? (
                  <button type="button" className="btn" onClick={() => void stopAnswer()}>
                    <Square className="size-3.5" aria-hidden />
                    {t("assistant.chat.stop")}
                  </button>
                ) : (
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={state.input.trim() === ""}
                    onClick={() => void sendQuestion()}
                  >
                    <Send className="size-3.5" aria-hidden />
                    {t("assistant.chat.send")}
                  </button>
                )}
              </div>
            </div>
          </>
        )}

        {source && <SourcePanel source={source} onClose={() => setSource(null)} />}
      </section>

      {sentOpen && current && (
        <SentLogDialog conversationId={current.id} onClose={() => setSentOpen(false)} />
      )}
      {active && <OpenNoteEditor />}
    </div>
  );
}
