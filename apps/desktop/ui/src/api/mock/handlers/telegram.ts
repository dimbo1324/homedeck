import type {
  KnowledgeFilters,
  KnowledgeHit,
  KnowledgeIndexStatus,
  KnowledgeSort,
  TelegramArchiveChoice,
  TelegramArchiveStatus,
  TelegramCollectorChat,
  TelegramCollectorState,
  TelegramCollectorStatus,
  TelegramLibraryAction,
  TelegramDialog,
  TelegramImportPreview,
  TelegramLibraryEntry,
  TelegramLibraryLookup,
  TelegramLoginEvent,
  TelegramLoginStep,
  TelegramMediaSettings,
  TelegramSettingsView,
  TelegramTrimShare,
  TelegramTrimSummary,
} from "../../types";
import type { MockContext, MockHandlers } from "../context";
import { isCollecting } from "@/lib/telegram/collector";

import { mockArchive, type MockMessage, mockMessages } from "../fixtures";

/** An optional numeric argument as the backend reads it: absent or null is none. */
const optionalNumber = (value: unknown): number | null =>
  value === null || value === undefined ? null : Number(value);

/** An optional text argument: absent or null is none. */
const optionalText = (value: unknown): string | null =>
  value === null || value === undefined ? null : String(value);

type Source = "demo" | "setting" | "default";

const refused = (code: string, message: string) => ({ code, message });

function queryProblem(query: string): { message: string; position: number } | null {
  let open: number | null = null;
  [...query].forEach((letter, index) => {
    if (letter !== '"') return;
    open = open === null ? index + 1 : null;
  });
  return open === null ? null : { message: "the closing quote is missing", position: open };
}

function matches(
  message: MockMessage,
  words: string[],
  without: string[],
  flags: { links: boolean; media: boolean; replies: boolean; deleted: boolean },
  chat: string | null,
): boolean {
  const text = message.text.toLowerCase();
  if (!words.every((word) => text.includes(word))) return false;
  if (without.some((word) => text.includes(word))) return false;
  if (message.deleted !== flags.deleted) return false;
  if (flags.links && !text.includes("https://")) return false;
  if (flags.media && message.media_type === null) return false;
  if (flags.replies && message.reply_to === null) return false;
  if (chat !== null && String(message.chat_id) !== chat) return false;
  return true;
}

const DAYS: Record<string, number> = {
  today: 1,
  yesterday: 2,
  "7d": 7,
  "30d": 30,
  "last week": 14,
};

export function telegramHandlers({ emit, tickMs }: MockContext): MockHandlers {
  let source: Source = "default";
  let index: KnowledgeIndexStatus = {
    state: "idle",
    indexed: 0,
    total: 0,
    postponed: 0,
    error_code: null,
  };
  const now = () => Math.floor(Date.now() / 1000);

  // The collector, as the application would see it through the engine: the keys, the
  // session, the library and what the chats are doing.
  let apiId = 0;
  let apiHashStored = false;
  let collectionEnabled = false;
  let authorized = false;
  let collector: TelegramCollectorState = "not_configured";
  let chats: TelegramCollectorChat[] = [];
  const library: TelegramLibraryEntry[] = [
    { index: 0, reference: "@example_group", name: "Example Group", enabled: true },
    { index: 1, reference: "t.me/+AbCdEf…Gh1234", name: null, enabled: false },
  ];

  let media: TelegramMediaSettings = { enabled: false, types: [], max_file_mb: 50 };

  const settings = (): TelegramSettingsView => ({
    api_id: apiId,
    api_hash_stored: apiHashStored,
    credential_store_ok: true,
    collection_enabled: collectionEnabled,
    media: { ...media, types: [...media.types] },
  });

  const running = () => isCollecting(collector);

  const lookups = (): TelegramLibraryLookup[] =>
    running()
      ? library
          .filter((entry) => entry.enabled)
          .map((entry, position) =>
            entry.reference.startsWith("@")
              ? { reference: entry.reference, status: "found", chat_id: -1001999000001 - position }
              : { reference: entry.reference, status: "need_to_join", chat_id: null },
          )
      : [];

  const collectorStatus = (): TelegramCollectorStatus => ({
    state: collector,
    chats,
    disk: null,
    flood_waits: [],
    warnings: [],
    library: lookups(),
    library_synced: running(),
  });

  const requireRunning = () => {
    if (!running()) throw refused("collector_not_running", "the collector is not running");
  };

  const dialogs = (): TelegramDialog[] =>
    [
      {
        chat_id: -1001999000001,
        kind: "supergroup",
        title: "Example Group",
        username: "example_group",
      },
      { chat_id: -1001999000005, kind: "channel", title: "Example News", username: null },
    ].map((dialog) => ({
      ...dialog,
      reference: dialog.username ? `@${dialog.username}` : String(dialog.chat_id),
      in_library: library.some(
        (entry) =>
          entry.reference === `@${dialog.username}` || entry.reference === String(dialog.chat_id),
      ),
    }));

  const trimSummary = (percent: TelegramTrimShare, applied: boolean): TelegramTrimSummary => ({
    applied,
    percent,
    records: percent * 4,
    parts: percent / 25,
    bytes: percent * 40_960,
    chats: applied
      ? []
      : [{ chat_id: -1001999000001, title: "Example Group", records: percent * 4 }],
  });

  const importPreview = (folder: string | null, applied: boolean): TelegramImportPreview => ({
    source: folder ?? "C:\\Users\\you\\AppData\\Local\\ChatImport",
    applied,
    imported: ["telegram.api_id", "telegram.api_hash", "recheck.days"],
    skipped: [{ key: "output.include_raw", reason: "homedeck never writes Telegram's raw data" }],
    api_hash: true,
    library: "C:\\Users\\you\\AppData\\Local\\ChatImport\\chats.toml",
    library_entries: 2,
    library_kept: library.length > 0,
    archive_root: null,
  });

  const collectedChats = (): TelegramCollectorChat[] =>
    library
      .filter((entry) => entry.enabled)
      .map((entry, position) => ({
        chat_id: -1001999000001 - position,
        title: entry.name ?? entry.reference,
        phase: "live",
        last_id: 900 + position,
        records: 40 - position,
        newest: now() - 600,
        oldest: now() - 30 * 86_400,
        paused: false,
        error: null,
        backfill_kind: "done" as const,
        backfill_progress: null,
        backfill_month: null,
        last_recheck: null,
      }));

  const renumber = () => library.forEach((entry, position) => (entry.index = position));

  const listing = (): TelegramLibraryEntry[] => library.map((entry) => ({ ...entry }));

  const requireConfigured = () => {
    if (apiId <= 0 || !apiHashStored) {
      throw refused("telegram_not_configured", "the account's api_id and api_hash are not set");
    }
  };

  const signIn = (step: TelegramLoginStep, problem: string | null = null): TelegramLoginEvent => ({
    step,
    problem,
    wait_seconds: null,
  });

  const build = () => {
    const total = mockMessages(now()).length;
    index = { state: "building", indexed: 0, total, postponed: 0, error_code: null };
    emit("knowledge:index", index);
    [0.4, 0.8, 1].forEach((share, step) => {
      setTimeout(
        () => {
          index = {
            state: share === 1 ? "ready" : "building",
            indexed: Math.round(total * share),
            total,
            postponed: 0,
            error_code: null,
          };
          emit("knowledge:index", index);
        },
        tickMs * (step + 1),
      );
    });
  };

  const archive = (): TelegramArchiveStatus => mockArchive(source, now());

  return {
    telegram_archive_status: () => archive(),
    telegram_set_archive: (args) => {
      const choice = args.choice as TelegramArchiveChoice;
      if (choice.kind === "path" && !choice.path.trim()) {
        throw refused("no_folder", "no archive folder was given");
      }
      source = choice.kind === "demo" ? "demo" : choice.kind === "path" ? "setting" : "default";
      if (source === "default") {
        index = { state: "idle", indexed: 0, total: 0, postponed: 0, error_code: null };
        emit("knowledge:index", index);
      } else build();
      return archive();
    },
    telegram_check: () =>
      source === "default"
        ? (() => {
            throw refused("not_an_archive", "there is no archive folder");
          })()
        : [
            {
              chat_id: -1001999000002,
              folder: "demo_1001999000002",
              severity: "info",
              message: "oldest messages were trimmed (manual_trim_50)",
            },
          ],
    telegram_export_json: (args) => ({
      path: `${archive().root}\\_exports\\demo_${-Number(args.chatId)}.json`,
      records: 40,
      skipped: 0,
    }),
    open_telegram_link: () => undefined,
    telegram_collector_status: () => collectorStatus(),
    telegram_load_settings: () => settings(),
    telegram_set_api_id: (args) => {
      apiId = Number(args.apiId);
      if (!authorized && apiId > 0 && apiHashStored) collector = "need_login";
      if (!authorized && (apiId <= 0 || !apiHashStored)) collector = "not_configured";
      return settings();
    },
    telegram_set_api_hash: (args) => {
      if (!String(args.apiHash).trim()) {
        throw refused("telegram_credentials", "api_hash must not be empty");
      }
      apiHashStored = true;
      if (!authorized) collector = apiId > 0 ? "need_login" : "not_configured";
      return settings();
    },
    telegram_clear_api_hash: () => {
      apiHashStored = false;
      if (!authorized) collector = "not_configured";
      return settings();
    },
    telegram_login_start: (args) => {
      void args.phone;
      requireConfigured();
      collector = "need_login";
      return signIn("need_code");
    },
    telegram_login_code: (args) =>
      String(args.code) === "12345" ? signIn("need_password") : signIn("need_code", "wrong_code"),
    telegram_login_password: () => {
      authorized = true;
      chats = collectionEnabled ? collectedChats() : [];
      collector = collectionEnabled ? "running" : "stopped";
      return signIn("authorized");
    },
    telegram_logout: () => {
      authorized = false;
      chats = [];
      collector = apiId > 0 && apiHashStored ? "need_login" : "not_configured";
      return collectorStatus();
    },
    telegram_start_collection: () => {
      requireConfigured();
      collectionEnabled = true;
      chats = authorized ? collectedChats() : [];
      collector = authorized ? "running" : "need_login";
      return collectorStatus();
    },
    telegram_stop_collection: () => {
      collectionEnabled = false;
      chats = [];
      collector = "stopped";
      return collectorStatus();
    },
    telegram_pause_collection: (args) => {
      const chat = optionalNumber(args.chat);
      for (const item of chats) if (chat === null || item.chat_id === chat) item.paused = true;
      collector = "paused";
      return collectorStatus();
    },
    telegram_resume_collection: (args) => {
      const chat = optionalNumber(args.chat);
      for (const item of chats) if (chat === null || item.chat_id === chat) item.paused = false;
      collector = "running";
      return collectorStatus();
    },
    telegram_library: () => listing(),
    telegram_library_add: (args) => {
      const reference = String(args.reference).trim();
      if (!reference) throw refused("bad_telegram_link", "the reference must not be empty");
      const raw = args.name === null || args.name === undefined ? "" : String(args.name).trim();
      library.push({ index: library.length, reference, name: raw || null, enabled: true });
      renumber();
      return listing();
    },
    telegram_library_set_enabled: (args) => {
      const entry = library[Number(args.index)];
      if (!entry) throw refused("unknown_chat", "the library has no such entry");
      entry.enabled = (args.action as TelegramLibraryAction) === "enable";
      return listing();
    },
    telegram_library_remove: (args) => {
      if (!library[Number(args.index)]) throw refused("unknown_chat", "no such entry");
      library.splice(Number(args.index), 1);
      renumber();
      return listing();
    },
    telegram_dialogs: () => {
      requireRunning();
      return dialogs();
    },
    telegram_recheck: (args) => {
      requireRunning();
      const chat = optionalNumber(args.chat);
      const at = now();
      for (const item of chats) if (chat === null || item.chat_id === chat) item.last_recheck = at;
      return chat === null ? chats.length : 1;
    },
    telegram_backfill_deeper: (args) =>
      optionalNumber(args.chat) === null ? Math.max(chats.length, 1) : 1,
    telegram_trim_preview: (args) => trimSummary(Number(args.percent) as TelegramTrimShare, false),
    telegram_trim: (args) => trimSummary(Number(args.percent) as TelegramTrimShare, true),
    telegram_repair: () => [],
    telegram_set_media: (args) => {
      media = args.media as TelegramMediaSettings;
      return settings();
    },
    telegram_import_preview: (args) => importPreview(optionalText(args.folder), false),
    telegram_import_apply: (args) => {
      if (running())
        throw refused("collector_running", "stop the collector before importing settings");
      apiId = 4242;
      apiHashStored = true;
      if (!authorized) collector = "need_login";
      return importPreview(optionalText(args.folder), true);
    },
    knowledge_status: () => index,
    knowledge_rebuild_index: () => {
      if (source === "default") {
        throw refused("index_unavailable", "there is no archive to index");
      }
      build();
      return index;
    },
    knowledge_resolve_period: (args) => {
      const text = String(args.text).trim().toLowerCase();
      const days = DAYS[text];
      if (days === undefined) throw refused("period_unrecognized", "this period is not understood");
      const until = now();
      return {
        since: until - days * 86_400,
        until,
        time_zone: "UTC",
        label: `${text} (UTC+00:00)`,
        source: String(args.text),
      };
    },
    knowledge_context: (args) => {
      const all = mockMessages(now()).filter((message) => message.chat_id === args.chatId);
      const at = all.findIndex((message) => message.msg_id === args.msgId);
      if (at < 0) throw refused("not_found", "the index has no such message");
      const slice = all.slice(Math.max(0, at - Number(args.before)), at + Number(args.after) + 1);
      return {
        chat_id: args.chatId,
        chat_title:
          mockArchive("demo", now()).chats.find((chat) => chat.chat_id === args.chatId)?.title ??
          "",
        messages: slice.map((message) => ({
          msg_id: message.msg_id,
          date: message.date,
          text: message.text,
          edited: message.edited,
          deleted: message.deleted,
          reply_to: message.reply_to,
          is_target: message.msg_id === args.msgId,
        })),
      };
    },
    knowledge_search: (args) => {
      if (source === "default") throw refused("index_unavailable", "there is no search index");
      const query = String(args.query);
      const problem = queryProblem(query);
      if (problem) {
        throw refused("query_invalid", `${problem.message} (character ${problem.position})`);
      }
      const filters = args.filters as KnowledgeFilters;
      const tokens = query.split(/\s+/).filter(Boolean);
      const words = tokens.filter((token) => !token.startsWith("-") && !token.includes(":"));
      const without = tokens
        .filter((token) => token.startsWith("-"))
        .map((token) => token.slice(1));
      const flags = {
        links: filters.links || tokens.includes("has:link"),
        media: filters.media || tokens.includes("has:media"),
        replies: filters.replies || tokens.includes("is:reply"),
        deleted: filters.deleted || tokens.includes("is:deleted"),
      };
      const days = filters.period ? DAYS[filters.period.toLowerCase()] : undefined;
      const sort = args.sort as KnowledgeSort;
      const found = mockMessages(now())
        .filter((message) =>
          matches(
            message,
            words.map((word) => word.replaceAll('"', "").toLowerCase()),
            without.map((word) => word.toLowerCase()),
            flags,
            filters.chat,
          ),
        )
        .filter((message) => days === undefined || message.date >= now() - days * 86_400);
      found.sort((a, b) => (sort === "oldest" ? a.date - b.date : b.date - a.date));
      const titles = new Map(archive().chats.map((chat) => [chat.chat_id, chat.title]));
      const offset = Number(args.offset);
      const hits: KnowledgeHit[] = found
        .slice(offset, offset + Number(args.limit))
        .map((message) => ({
          chat_id: message.chat_id,
          chat_title: titles.get(message.chat_id) ?? "",
          msg_id: message.msg_id,
          date: message.date,
          text: message.text,
          edited: message.edited,
          deleted: message.deleted,
          reply_to: message.reply_to,
          media_type: message.media_type,
          link:
            source === "demo"
              ? null
              : `https://t.me/c/${-message.chat_id - 1_000_000_000_000}/${message.msg_id}`,
        }));
      return {
        hits,
        total: found.length,
        total_is_exact: true,
        searched_only_newest: null,
        periods: days === undefined ? [] : [`${filters.period} (UTC+00:00)`],
        index,
      };
    },
  };
}
