import { beforeEach, describe, expect, it } from "vitest";

import { setTransport, type Transport } from "@/api/transport";

import * as client from "./knowledge";

import modRs from "../../../../src-tauri/src/commands/knowledge/mod.rs?raw";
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
  for (const match of modRs.matchAll(pattern)) {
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
