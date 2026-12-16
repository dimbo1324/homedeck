import type {
  AssistantAnswer,
  AssistantCitation,
  AssistantConversation,
  AssistantConversationInfo,
  AssistantProfileView,
  AssistantSentEntry,
  AssistantSettings,
  AssistantToolStep,
  AssistantTurn,
  ProviderProfile,
} from "../../types";
import type { MockContext, MockHandlers } from "../context";
import { mockMessages } from "../fixtures";

const refused = (code: string, message: string) => ({ code, message });

const PROFILES: ProviderProfile[] = [
  {
    id: "demo",
    kind: "demo",
    display_name: "Demo (no key, no network)",
    base_url: "",
    model: "demo",
    key_required: false,
    supports_tools: "auto",
    context_tokens: 32000,
    max_output_tokens: 2000,
    max_tokens_field: "max_tokens",
    extra_headers: [],
  },
  {
    id: "groq",
    kind: "openai_compatible",
    display_name: "Groq",
    base_url: "https://api.groq.com/openai/v1",
    model: "",
    key_required: true,
    supports_tools: "auto",
    context_tokens: 128000,
    max_output_tokens: 4000,
    max_tokens_field: "max_tokens",
    extra_headers: [],
  },
  {
    id: "ollama",
    kind: "openai_compatible",
    display_name: "Ollama (local)",
    base_url: "http://localhost:11434/v1",
    model: "llama3",
    key_required: false,
    supports_tools: "auto",
    context_tokens: 32000,
    max_output_tokens: 2000,
    max_tokens_field: "max_tokens",
    extra_headers: [],
  },
  {
    id: "claude",
    kind: "anthropic",
    display_name: "Anthropic Claude",
    base_url: "https://api.anthropic.com",
    model: "claude-sonnet-5-5",
    key_required: true,
    supports_tools: "yes",
    context_tokens: 1000000,
    max_output_tokens: 8000,
    max_tokens_field: "max_tokens",
    extra_headers: [],
  },
];

function defaultSettings(): AssistantSettings {
  return {
    schema: 1,
    active_profile: "demo",
    profiles: PROFILES.map((profile) => ({ ...profile })),
    period: { policy: "ask", default: "7d", week_start: "monday", time_zone: "" },
    privacy: { mask_phones_and_emails: true, max_snippet_chars: 600, max_results_per_call: 20 },
    limits: {
      max_rounds: 8,
      max_calls_per_round: 6,
      tool_output_tokens: 3000,
      context_share: 0.6,
      answer_timeout_seconds: 300,
    },
    sent_log: { enabled: true, retention_days: 30, max_megabytes: 200 },
  };
}

const PERIOD_DAYS: Array<[RegExp, number]> = [
  [/24 hours|24 часа|yesterday|вчера/i, 1],
  [/7 days|7d|week|7 дней|недел/i, 7],
  [/30 days|30d|month|30 дней|месяц/i, 30],
];

const DAY = 86_400;

export function assistantHandlers({
  emit,
  tickMs,
  settings: appSettings,
}: MockContext): MockHandlers {
  let current = defaultSettings();
  const keys = new Set<string>();
  const conversations = new Map<string, AssistantConversation & { created: number }>();
  const sent = new Map<string, AssistantSentEntry[]>();
  let nextRun = 0;
  let nextConversation = 0;
  let busy: string | null = null;
  const now = () => Math.floor(Date.now() / 1000);
  const later = (ticks: number, action: () => void) => setTimeout(action, ticks * tickMs);

  const view = (profile: ProviderProfile): AssistantProfileView => {
    const hostOf = (): string | null => {
      try {
        return profile.kind === "demo" ? null : new URL(profile.base_url).hostname;
      } catch {
        return null;
      }
    };
    const host = hostOf();
    const local = host === "localhost" || host === "127.0.0.1" || host === "::1";
    return {
      ...profile,
      key_stored: keys.has(profile.id),
      cloud: profile.kind !== "demo" && !local,
      host,
    };
  };

  const profileOf = (id: unknown): ProviderProfile => {
    const found = current.profiles.find((profile) => profile.id === id);
    if (!found) throw refused("assistant_no_profile", "there is no such profile");
    return found;
  };

  const info = (
    conversation: AssistantConversation & { created: number },
  ): AssistantConversationInfo => ({
    id: conversation.id,
    title: conversation.title,
    profile_id: conversation.profile_id,
    model: conversation.model,
    created_at: conversation.created,
    updated_at: conversation.created,
  });

  function answerTo(question: string, pinned: string | null) {
    const asked = pinned ?? question;
    const days = PERIOD_DAYS.find(([pattern]) => pattern.test(asked))?.[1] ?? null;
    if (days === null) {
      const step: AssistantToolStep = {
        name: "search_messages",
        arguments: { query: question },
        summary: `search_messages · query: ${question.slice(0, 60)}`,
        outcome: "period_required: say which period to search.",
        is_error: true,
        hits: 0,
      };
      return {
        steps: [step],
        text: "Which period should I search? For example: the last 24 hours, the last 7 days or the last 30 days.",
        citations: [] as AssistantCitation[],
        periodRequired: true,
      };
    }
    const words = question
      .toLowerCase()
      .split(/[^\p{L}\p{N}]+/u)
      .filter((word) => word.length > 3 && !PERIOD_DAYS.some(([pattern]) => pattern.test(word)));
    const since = now() - days * DAY;
    const found = mockMessages(now())
      .filter((message) => !message.deleted && message.date >= since)
      .filter(
        (message) =>
          words.length === 0 || words.some((word) => message.text.toLowerCase().includes(word)),
      )
      .slice(-3);
    const step: AssistantToolStep = {
      name: "search_messages",
      arguments: { query: words.join(" OR "), period: asked },
      summary: `search_messages · query: ${words.join(" OR ")} · period: ${asked}`,
      outcome: `total: ${found.length}, shown: ${found.length} (offset 0), sort: newest`,
      is_error: false,
      hits: found.length,
    };
    const text =
      found.length === 0
        ? "I found nothing in the archive for that period."
        : `Here is what the archive holds:\n\n${found
            .map((message) => `- ${message.text} [c:${message.chat_id}:${message.msg_id}]`)
            .join("\n")}\n\nPeriod: the last ${days} days.`;
    return {
      steps: [step],
      text,
      citations: found.map((message) => ({
        source: { chat_id: message.chat_id, msg_id: message.msg_id },
        verified: true,
      })),
      periodRequired: false,
    };
  }

  return {
    assistant_status: () => ({
      enabled: appSettings.current.ai_api_enabled,
      active_profile: current.active_profile,
      profiles: current.profiles.map(view),
      busy: busy !== null,
    }),
    assistant_load_settings: () => structuredClone(current),
    assistant_presets: () => structuredClone(defaultSettings().profiles),
    assistant_save_settings: (args) => {
      current = structuredClone(args.settings as AssistantSettings);
      return structuredClone(current);
    },
    assistant_save_profile: (args) => {
      const profile = args.profile as ProviderProfile;
      if (profile.kind !== "demo" && profile.base_url.toLowerCase().startsWith("http://")) {
        const host = new URL(profile.base_url).hostname;
        if (!["localhost", "127.0.0.1", "::1"].includes(host)) {
          throw refused("assistant_bad_profile", "http is for this computer only");
        }
      }
      const at = current.profiles.findIndex((known) => known.id === profile.id);
      if (at < 0) current.profiles.push({ ...profile });
      else current.profiles[at] = { ...profile };
      return structuredClone(current);
    },
    assistant_select_profile: (args) => {
      profileOf(args.profileId);
      current.active_profile = String(args.profileId);
      return structuredClone(current);
    },
    assistant_delete_profile: (args) => {
      if (args.profileId === "demo") {
        throw refused("assistant_invalid", "the demo profile cannot be deleted");
      }
      current.profiles = current.profiles.filter((profile) => profile.id !== args.profileId);
      keys.delete(String(args.profileId));
      if (current.active_profile === args.profileId) current.active_profile = "demo";
      return structuredClone(current);
    },
    assistant_set_key: (args) => {
      const profile = profileOf(args.profileId);
      if (!profile.key_required) throw refused("assistant_invalid", "this profile needs no key");
      if (typeof args.key !== "string" || args.key.trim() === "") {
        throw refused("assistant_invalid", "that is not a usable key");
      }
      keys.add(profile.id);
      return true;
    },
    assistant_clear_key: (args) => {
      keys.delete(String(args.profileId));
      return false;
    },
    assistant_list_models: (args) => {
      const profile = profileOf(args.profileId);
      if (profile.kind === "demo") return ["demo"];
      if (!appSettings.current.ai_api_enabled) {
        throw refused("ai_disabled", "sending to a model is switched off");
      }
      if (profile.key_required && !keys.has(profile.id)) {
        throw refused("no_stored_key", "no key is stored for this profile");
      }
      return profile.kind === "anthropic"
        ? ["claude-haiku-5-5", "claude-opus-5-5", "claude-sonnet-5-5"]
        : ["llama-3.1-8b", "mixtral-8x7b"];
    },
    assistant_send: (args) => {
      const question = String(args.question ?? "").trim();
      if (question === "") throw refused("assistant_invalid", "the question is empty");
      if (busy) throw refused("assistant_busy", "an answer is already being made");
      const profile = profileOf(current.active_profile);
      const cloud = view(profile).cloud;
      if (profile.kind !== "demo" && !appSettings.current.ai_api_enabled) {
        throw refused("ai_disabled", "sending to a model is switched off");
      }
      if (profile.key_required && !keys.has(profile.id)) {
        throw refused("no_stored_key", "no key is stored for this profile");
      }
      const runId = `answer-${++nextRun}`;
      busy = runId;
      let conversation = args.conversationId
        ? conversations.get(String(args.conversationId))
        : undefined;
      if (args.conversationId && !conversation) {
        throw refused("assistant_no_conversation", "there is no such conversation");
      }
      if (!conversation) {
        const id = String(++nextConversation).padStart(32, "0");
        conversation = {
          id,
          title: question.split(/\s+/).slice(0, 8).join(" "),
          profile_id: profile.id,
          model: profile.model,
          turns: [],
          created: now(),
        };
        conversations.set(id, conversation);
      }
      const chosen = conversation;
      const userTurn: AssistantTurn = {
        seq: chosen.turns.length + 1,
        role: "user",
        text: question,
        cancelled: false,
        steps: [],
        citations: [],
        input_tokens: null,
        output_tokens: null,
        period_required: false,
      };
      chosen.turns.push(userTurn);
      const result = answerTo(question, (args.pinnedPeriod as string | null) ?? null);
      const pieces = result.text.split(/(?<=\s)/);
      later(1, () =>
        emit("assistant:event", { run_id: runId, kind: "started", conversation_id: chosen.id }),
      );
      later(2, () => {
        for (const step of result.steps) {
          emit("assistant:event", { run_id: runId, kind: "tool_started", name: step.name });
          emit("assistant:event", { run_id: runId, kind: "tool", step });
        }
        if (result.periodRequired)
          emit("assistant:event", { run_id: runId, kind: "period_required" });
      });
      pieces.forEach((text, index) =>
        later(3 + index, () => {
          if (busy !== runId) return;
          emit("assistant:event", { run_id: runId, kind: "delta", text });
        }),
      );
      later(4 + pieces.length, () => {
        if (busy !== runId) return;
        busy = null;
        const answer: AssistantAnswer = {
          conversation_id: chosen.id,
          turn_seq: chosen.turns.length + 1,
          text: result.text,
          citations: result.citations,
          steps: result.steps,
          input_tokens: 120,
          output_tokens: 40,
          period_required: result.periodRequired,
          cancelled: false,
          stopped: null,
          tools_unsupported: false,
        };
        chosen.turns.push({
          seq: answer.turn_seq ?? 0,
          role: "assistant",
          text: answer.text,
          cancelled: false,
          steps: answer.steps,
          citations: answer.citations.map((citation) => ({
            ...citation.source,
            verified: citation.verified,
          })),
          input_tokens: 120,
          output_tokens: 40,
          period_required: answer.period_required,
        });
        if (cloud) {
          sent.set(chosen.id, [
            ...(sent.get(chosen.id) ?? []),
            {
              n: (sent.get(chosen.id)?.length ?? 0) + 1,
              user_turn: userTurn.seq,
              created_at: now(),
              request: {
                model: profile.model,
                system: "You answer questions about the user's archive…",
                messages: [{ role: "user", blocks: [{ type: "text", text: question }] }],
                tools: [{ name: "search_messages", description: "Search." }],
                max_output_tokens: profile.max_output_tokens,
                temperature: null,
              },
            },
          ]);
        }
        emit("assistant:finished", {
          run_id: runId,
          ok: true,
          cancelled: false,
          error: null,
          error_code: null,
          answer,
        });
      });
      return runId;
    },
    assistant_cancel: (args) => {
      const runId = String(args.runId);
      if (busy === runId) {
        busy = null;
        later(1, () =>
          emit("assistant:finished", {
            run_id: runId,
            ok: true,
            cancelled: true,
            error: null,
            error_code: null,
            answer: null,
          }),
        );
      }
      return undefined;
    },
    assistant_conversations: (args) => {
      const search = typeof args.search === "string" ? args.search.toLowerCase() : "";
      return [...conversations.values()]
        .filter((conversation) => conversation.title.toLowerCase().includes(search))
        .map(info)
        .reverse();
    },
    assistant_conversation: (args) => {
      const found = conversations.get(String(args.conversationId));
      if (!found) throw refused("assistant_no_conversation", "there is no such conversation");
      return structuredClone(found);
    },
    assistant_rename_conversation: (args) => {
      const found = conversations.get(String(args.conversationId));
      if (!found) throw refused("assistant_no_conversation", "there is no such conversation");
      found.title = String(args.title);
      return undefined;
    },
    assistant_delete_conversation: (args) => {
      conversations.delete(String(args.conversationId));
      sent.delete(String(args.conversationId));
      return undefined;
    },
    assistant_sent_log: (args) => sent.get(String(args.conversationId)) ?? [],
    assistant_pseudonyms: () => [{ alias: "u1", name: "Ana" }],
    assistant_clear_sent_log: () => {
      sent.clear();
      return undefined;
    },
  };
}
