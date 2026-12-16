import { beforeEach, describe, expect, it } from "vitest";

import { setTransport, type Transport } from "@/api/transport";

import * as client from "./knowledge";

import modRs from "../../../../src-tauri/src/commands/knowledge/mod.rs?raw";
import packsRs from "../../../../src-tauri/src/commands/knowledge/packs.rs?raw";
import userdataRs from "../../../../src-tauri/src/commands/knowledge/userdata.rs?raw";
import libRs from "../../../../src-tauri/src/lib.rs?raw";

interface Recorded {
  command: string;
  args: Record<string, unknown> | undefined;
}

const invoked: Recorded[] = [];
const listened: string[] = [];

const recorder: Transport = {
  kind: "mock",
  invoke: (command, args) => {
    invoked.push({ command, args });
    return Promise.resolve(undefined as never);
  },
  listen: (event) => {
    listened.push(event);
    return Promise.resolve(() => {});
  },
  pickDirectory: () => Promise.resolve(null),
  pickSaveFile: () => Promise.resolve(null),
  pickOpenFile: () => Promise.resolve(null),
  pickOpenFiles: () => Promise.resolve([]),
  openPath: () => Promise.resolve(),
  revealPath: () => Promise.resolve(),
  onDragDrop: () => Promise.resolve(() => {}),
  closeWindow: () => Promise.resolve(false),
};

beforeEach(() => {
  invoked.length = 0;
  listened.length = 0;
  setTransport(recorder);
});

const camel = (name: string) =>
  name.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());

function rustCommands(): Map<string, string[]> {
  const commands = new Map<string, string[]>();
  const pattern =
    /#\[tauri::command\]\s*pub\s+(?:async\s+)?fn\s+(\w+)(?:<[^>]*>)?\(([\s\S]*?)\)\s*->/g;
  for (const match of [modRs, userdataRs, packsRs].flatMap((source) => [
    ...source.matchAll(pattern),
  ])) {
    const params = [
      ...(match[2] ?? "").matchAll(/(?:^|,)\s*(?:mut\s+)?(\w+):\s*([^,\n]+(?:<[^>]*>)?)/g),
    ]
      .filter((param) => !/^(AppHandle|State)\b/.test((param[2] ?? "").trim()))
      .map((param) => camel(param[1] as string));
    commands.set(match[1] as string, params);
  }
  return commands;
}

function rustEvents(): string[] {
  return [...modRs.matchAll(/pub const \w*EVENT: &str = "([^"]+)";/g)].map(
    (match) => match[1] as string,
  );
}

const FILTERS = {
  chat: null,
  period: null,
  links: false,
  media: false,
  replies: false,
  deleted: false,
};

const CALLS: Array<[string, Record<string, unknown>, () => Promise<unknown>]> = [
  ["knowledge_status", {}, () => client.knowledgeStatus()],
  [
    "knowledge_search",
    { query: "bank", filters: FILTERS, sort: "newest", limit: 50, offset: 0 },
    () => client.knowledgeSearch("bank", FILTERS, "newest", 50, 0),
  ],
  [
    "knowledge_context",
    { chatId: -1, msgId: 2, before: 3, after: 3 },
    () => client.knowledgeContext(-1, 2, 3, 3),
  ],
  [
    "knowledge_resolve_period",
    { text: "last week" },
    () => client.knowledgeResolvePeriod("last week"),
  ],
  ["knowledge_rebuild_index", {}, () => client.knowledgeRebuildIndex()],
  ["knowledge_notes", { query: null }, () => client.knowledgeNotes(null)],
  [
    "knowledge_save_note",
    {
      note: {
        id: null,
        title: "t",
        body: "b",
        tags: [],
        valid_from: null,
        valid_to: null,
        sources: [],
        conversation_id: null,
        from_assistant: false,
      },
    },
    () =>
      client.knowledgeSaveNote({
        id: null,
        title: "t",
        body: "b",
        tags: [],
        valid_from: null,
        valid_to: null,
        sources: [],
        conversation_id: null,
        from_assistant: false,
      }),
  ],
  ["knowledge_delete_note", { id: "n" }, () => client.knowledgeDeleteNote("n")],
  ["knowledge_saved_queries", {}, () => client.knowledgeSavedQueries()],
  [
    "knowledge_save_query",
    { title: "t", query: "bank", filters: {} },
    () => client.knowledgeSaveQuery("t", "bank", {}),
  ],
  ["knowledge_delete_query", { id: "q" }, () => client.knowledgeDeleteQuery("q")],
  ["knowledge_topics", {}, () => client.knowledgeTopics()],
  ["knowledge_packs", {}, () => client.knowledgePacks()],
  [
    "knowledge_pack_create",
    { selection: { title: "t", chats: [], since_month: null, until_month: null } },
    () =>
      client.knowledgePackCreate({ title: "t", chats: [], since_month: null, until_month: null }),
  ],
  [
    "knowledge_pack_move_out",
    { title: "t", chats: [-1], beforeMonth: "2026-01" },
    () => client.knowledgePackMoveOut("t", [-1], "2026-01"),
  ],
  ["knowledge_pack_merge_back", { id: "p" }, () => client.knowledgePackMergeBack("p")],
  [
    "knowledge_pack_export",
    { id: "p", path: "/x.zip" },
    () => client.knowledgePackExport("p", "/x.zip"),
  ],
  ["knowledge_pack_import", { path: "/x.zip" }, () => client.knowledgePackImport("/x.zip")],
  ["knowledge_pack_verify", { id: "p" }, () => client.knowledgePackVerify("p")],
  ["knowledge_pack_mount", { id: "p", mounted: true }, () => client.knowledgePackMount("p", true)],
];

describe("the search client against the Tauri commands", () => {
  it.each(CALLS)("%s sends the arguments the Rust command declares", async (command, args, run) => {
    await run();
    const sent = Object.keys(args).length === 0 ? undefined : args;
    expect(invoked).toEqual([{ command, args: sent }]);
    const declared = rustCommands().get(command);
    expect(declared, `${command} is declared under src-tauri`).toBeDefined();
    expect(Object.keys(args).sort()).toEqual([...(declared ?? [])].sort());
  });

  it("covers every search command the shell registers, and the shell registers every one", () => {
    const registered = [...libRs.matchAll(/commands::knowledge::(?:\w+::)?(\w+),/g)].map(
      (match) => match[1] as string,
    );
    expect(registered.sort()).toEqual(CALLS.map(([command]) => command).sort());
    expect([...rustCommands().keys()].sort()).toEqual(registered.sort());
  });

  it("listens to exactly the events the shell emits", async () => {
    await client.onKnowledgeIndex(() => {});
    expect([...listened].sort()).toEqual(rustEvents().sort());
    expect(rustEvents()).toEqual(["knowledge:index"]);
  });
});
