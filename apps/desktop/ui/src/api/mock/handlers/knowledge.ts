// The knowledge base as the mock backend keeps it: notes, saved queries, topics and packs,
// in memory for the length of one session.
import type {
  KnowledgeNote,
  KnowledgeNoteInput,
  KnowledgePack,
  KnowledgePackSelection,
  KnowledgeSavedQuery,
} from "../../types";
import type { MockHandlers } from "../context";

const refused = (code: string, message: string) => ({ code, message });

const DAY = 86_400;

export function knowledgeHandlers(): MockHandlers {
  const now = () => Math.floor(Date.now() / 1000);
  let serial = 0;
  const nextId = (prefix: string) => `${prefix}-${++serial}`;
  const notes: KnowledgeNote[] = [];
  const queries: KnowledgeSavedQuery[] = [];
  const packs: KnowledgePack[] = [
    {
      id: "uruguay-banks-2024",
      title: "Uruguay banks 2024",
      created_at: now() - 30 * DAY,
      since: now() - 700 * DAY,
      until: now() - 335 * DAY,
      chats: [{ chat_id: -1001999000001, title: "Example Group" }],
      records: 1820,
      bytes: 962_145,
      mounted: false,
      path: "C:\\archive\\_packs\\uruguay-banks-2024",
    },
  ];

  const note = (input: KnowledgeNoteInput, previous?: KnowledgeNote): KnowledgeNote => {
    if (!input.title.trim() || !input.body.trim()) {
      throw refused("knowledge_invalid", "a note needs a title and a text");
    }
    const at = now();
    return {
      id: previous?.id ?? nextId("note"),
      pack_id: "live",
      title: input.title.trim(),
      body: input.body.trim(),
      tags: input.tags,
      valid_from: input.valid_from,
      valid_to: input.valid_to,
      origin: input.from_assistant ? "assistant" : "manual",
      conversation_id: input.conversation_id,
      created_at: previous?.created_at ?? at,
      updated_at: at,
      sources: input.sources,
      outdated: input.valid_to !== null && input.valid_to < at,
    };
  };

  const pack = (id: string) => {
    const found = packs.find((item) => item.id === id);
    if (!found) throw refused("no_such_pack", "there is no such pack");
    return found;
  };

  return {
    knowledge_notes: (args) => {
      const query = typeof args.query === "string" ? args.query.trim().toLowerCase() : "";
      const sorted = [...notes].sort((a, b) => b.updated_at - a.updated_at);
      return query
        ? sorted.filter((item) => `${item.title} ${item.body}`.toLowerCase().includes(query))
        : sorted;
    },
    knowledge_save_note: (args) => {
      const input = args.note as KnowledgeNoteInput;
      const at = input.id ? notes.findIndex((item) => item.id === input.id) : -1;
      if (input.id && at < 0) throw refused("not_found", "there is no such note");
      const saved = note(input, at >= 0 ? notes[at] : undefined);
      if (at >= 0) notes[at] = saved;
      else notes.push(saved);
      return saved;
    },
    knowledge_delete_note: (args) => {
      const at = notes.findIndex((item) => item.id === args.id);
      if (at >= 0) notes.splice(at, 1);
      return at >= 0;
    },
    knowledge_saved_queries: () => [...queries],
    knowledge_save_query: (args) => {
      const saved: KnowledgeSavedQuery = {
        id: nextId("query"),
        title: String(args.title).trim(),
        query: String(args.query),
        filters: (args.filters as Record<string, unknown>) ?? {},
        created_at: now(),
      };
      if (!saved.title) throw refused("knowledge_invalid", "a saved query needs a title");
      queries.push(saved);
      return saved;
    },
    knowledge_delete_query: (args) => {
      const at = queries.findIndex((item) => item.id === args.id);
      if (at >= 0) queries.splice(at, 1);
      return at >= 0;
    },
    knowledge_topics: () => [
      { id: "banks", title: "Banks", messages: 37 },
      { id: "documents", title: "Documents and residency", messages: 12 },
    ],
    knowledge_packs: () => packs.map((item) => ({ ...item })),
    knowledge_pack_create: (args) => {
      const selection = args.selection as KnowledgePackSelection;
      if (!selection.title.trim()) throw refused("knowledge_invalid", "a pack needs a title");
      const created: KnowledgePack = {
        id: nextId("pack"),
        title: selection.title.trim(),
        created_at: now(),
        since: now() - 90 * DAY,
        until: now() - 30 * DAY,
        chats: [{ chat_id: -1001999000001, title: "Example Group" }],
        records: 240,
        bytes: 122_880,
        mounted: false,
        path: "C:\\archive\\_packs\\new",
      };
      packs.unshift(created);
      return created;
    },
    knowledge_pack_move_out: (args) => {
      const created: KnowledgePack = {
        id: nextId("pack"),
        title: String(args.title).trim() || "Moved out",
        created_at: now(),
        since: now() - 400 * DAY,
        until: now() - 365 * DAY,
        chats: [{ chat_id: -1001999000001, title: "Example Group" }],
        records: 120,
        bytes: 61_440,
        mounted: false,
        path: "C:\\archive\\_packs\\moved",
      };
      packs.unshift(created);
      return { pack: created, changed: 3 };
    },
    knowledge_pack_merge_back: (args) => ({ pack: pack(String(args.id)), changed: 120 }),
    knowledge_pack_export: (args) => {
      pack(String(args.id));
      return String(args.path);
    },
    knowledge_pack_import: () => {
      throw refused("pack_refused", "not a pack this version accepts: a link");
    },
    knowledge_pack_verify: (args) => ({
      matched: pack(String(args.id)).records > 0 ? 4 : 0,
      changed: [],
      missing: [],
      unlisted: [],
    }),
    knowledge_pack_mount: (args) => {
      pack(String(args.id)).mounted = Boolean(args.mounted);
      return packs.map((item) => ({ ...item }));
    },
  };
}
