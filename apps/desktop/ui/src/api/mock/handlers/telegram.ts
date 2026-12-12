import type {
  KnowledgeFilters,
  KnowledgeHit,
  KnowledgeIndexStatus,
  KnowledgeSort,
  TelegramArchiveChoice,
  TelegramArchiveStatus,
} from "../../types";
import type { MockContext, MockHandlers } from "../context";
import { mockArchive, type MockMessage, mockMessages } from "../fixtures";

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
