import { beforeEach, describe, expect, it } from "vitest";

import { setTransport, type Transport } from "@/api/transport";

import * as client from "./assistant";

import modRs from "../../../../src-tauri/src/commands/assistant/mod.rs?raw";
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

const SETTINGS = {
  schema: 1,
  active_profile: "demo",
  profiles: [],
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
} as const;

const PROFILE = {
  id: "mine",
  kind: "openai_compatible",
  display_name: "Mine",
  base_url: "http://localhost:11434/v1",
  model: "llama",
  key_required: false,
  supports_tools: "auto",
  context_tokens: 32000,
  max_output_tokens: 2000,
  max_tokens_field: "max_tokens",
  extra_headers: [],
} as const;

const ID = "0123456789abcdef0123456789abcdef";

const CALLS: Array<[string, Record<string, unknown>, () => Promise<unknown>]> = [
  ["assistant_status", {}, () => client.assistantStatus()],
  ["assistant_load_settings", {}, () => client.assistantLoadSettings()],
  ["assistant_presets", {}, () => client.assistantPresets()],
  [
    "assistant_save_settings",
    { settings: SETTINGS },
    () => client.assistantSaveSettings({ ...SETTINGS, profiles: [] }),
  ],
  [
    "assistant_save_profile",
    { profile: PROFILE },
    () => client.assistantSaveProfile({ ...PROFILE, extra_headers: [] }),
  ],
  ["assistant_select_profile", { profileId: "demo" }, () => client.assistantSelectProfile("demo")],
  ["assistant_delete_profile", { profileId: "mine" }, () => client.assistantDeleteProfile("mine")],
  [
    "assistant_set_key",
    { profileId: "claude", key: "a key" },
    () => client.assistantSetKey("claude", "a key"),
  ],
  ["assistant_clear_key", { profileId: "claude" }, () => client.assistantClearKey("claude")],
  ["assistant_list_models", { profileId: "groq" }, () => client.assistantListModels("groq")],
  [
    "assistant_send",
    { question: "q", conversationId: null, pinnedPeriod: "7d" },
    () => client.assistantSend("q", null, "7d"),
  ],
  ["assistant_cancel", { runId: "run-1" }, () => client.assistantCancel("run-1")],
  ["assistant_conversations", { search: null }, () => client.assistantConversations(null)],
  ["assistant_conversation", { conversationId: ID }, () => client.assistantConversation(ID)],
  [
    "assistant_rename_conversation",
    { conversationId: ID, title: "t" },
    () => client.assistantRenameConversation(ID, "t"),
  ],
  [
    "assistant_delete_conversation",
    { conversationId: ID },
    () => client.assistantDeleteConversation(ID),
  ],
  ["assistant_sent_log", { conversationId: ID }, () => client.assistantSentLog(ID)],
  ["assistant_clear_sent_log", {}, () => client.assistantClearSentLog()],
  ["assistant_pseudonyms", { conversationId: ID }, () => client.assistantPseudonyms(ID)],
];

describe("the assistant client against the Tauri commands", () => {
  it.each(CALLS)("%s sends the arguments the Rust command declares", async (command, args, run) => {
    await run();
    const sent = Object.keys(args).length === 0 ? undefined : args;
    expect(invoked).toEqual([{ command, args: sent }]);
    const declared = rustCommands().get(command);
    expect(declared, `${command} is declared under src-tauri`).toBeDefined();
    expect(Object.keys(args).sort()).toEqual([...(declared ?? [])].sort());
  });

  it("covers every assistant command the shell registers, and the shell registers every one", () => {
    const registered = [...libRs.matchAll(/commands::assistant::(?:\w+::)?(\w+),/g)].map(
      (match) => match[1] as string,
    );
    expect(registered.sort()).toEqual(CALLS.map(([command]) => command).sort());
    expect([...rustCommands().keys()].sort()).toEqual(registered.sort());
  });

  it("listens to exactly the events the shell emits", async () => {
    await client.onAssistantEvent(() => {});
    await client.onAssistantFinished(() => {});
    expect([...listened].sort()).toEqual(rustEvents().sort());
    expect(rustEvents().sort()).toEqual(["assistant:event", "assistant:finished"]);
  });

  it("never sends a key anywhere but the one command made for it", () => {
    const carrying = CALLS.filter(([, args]) => "key" in args).map(([command]) => command);
    expect(carrying).toEqual(["assistant_set_key"]);
  });
});
