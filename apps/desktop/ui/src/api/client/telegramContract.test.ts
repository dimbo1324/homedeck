import { beforeEach, describe, expect, it } from "vitest";

import { setTransport, type Transport } from "@/api/transport";

import * as client from "./telegram";

import dtoRs from "../../../../src-tauri/src/dto/telegram.rs?raw";
import controlRs from "../../../../src-tauri/src/commands/telegram/control.rs?raw";
import linkRs from "../../../../src-tauri/src/commands/telegram/link.rs?raw";
import modRs from "../../../../src-tauri/src/commands/telegram/mod.rs?raw";
import upkeepRs from "../../../../src-tauri/src/commands/telegram/upkeep.rs?raw";
import libRs from "../../../../src-tauri/src/lib.rs?raw";

interface Recorded {
  command: string;
  args: Record<string, unknown> | undefined;
}

const invoked: Recorded[] = [];

const recorder: Transport = {
  kind: "mock",
  invoke: (command, args) => {
    invoked.push({ command, args });
    return Promise.resolve(undefined as never);
  },
  listen: () => Promise.resolve(() => {}),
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
  setTransport(recorder);
});

const camel = (name: string) =>
  name.replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());

/** Each `#[tauri::command]` of the module and the JavaScript names of its arguments. */
function rustCommands(): Map<string, string[]> {
  const commands = new Map<string, string[]>();
  const pattern =
    /#\[tauri::command\]\s*pub\s+(?:async\s+)?fn\s+(\w+)(?:<[^>]*>)?\(([\s\S]*?)\)\s*->/g;
  for (const source of [modRs, linkRs, controlRs, upkeepRs]) {
    for (const match of source.matchAll(pattern)) {
      const params = [
        ...(match[2] ?? "").matchAll(/(?:^|,)\s*(?:mut\s+)?(\w+):\s*([^,\n]+(?:<[^>]*>)?)/g),
      ]
        .filter((param) => !/^(AppHandle|State)\b/.test((param[2] ?? "").trim()))
        .map((param) => camel(param[1] as string));
      commands.set(match[1] as string, params);
    }
  }
  return commands;
}

const CALLS: Array<[string, Record<string, unknown>, () => Promise<unknown>]> = [
  ["telegram_archive_status", {}, () => client.telegramArchiveStatus()],
  [
    "telegram_set_archive",
    { choice: { kind: "demo" } },
    () => client.telegramSetArchive({ kind: "demo" }),
  ],
  ["telegram_check", {}, () => client.telegramCheck()],
  [
    "telegram_export_json",
    { chatId: -5, names: false },
    () => client.telegramExportJson(-5, false),
  ],
  [
    "open_telegram_link",
    { url: "https://t.me/example_user/1" },
    () => client.openTelegramLink("https://t.me/example_user/1"),
  ],
  ["telegram_collector_status", {}, () => client.telegramCollectorStatus()],
  ["telegram_load_settings", {}, () => client.telegramLoadSettings()],
  ["telegram_set_api_id", { apiId: 12345 }, () => client.telegramSetApiId(12345)],
  ["telegram_set_api_hash", { apiHash: "0123" }, () => client.telegramSetApiHash("0123")],
  ["telegram_clear_api_hash", {}, () => client.telegramClearApiHash()],
  ["telegram_login_start", { phone: "+100" }, () => client.telegramLoginStart("+100")],
  ["telegram_login_code", { code: "12345" }, () => client.telegramLoginCode("12345")],
  ["telegram_login_password", { password: "x" }, () => client.telegramLoginPassword("x")],
  ["telegram_logout", {}, () => client.telegramLogout()],
  ["telegram_start_collection", {}, () => client.telegramStartCollection()],
  ["telegram_stop_collection", {}, () => client.telegramStopCollection()],
  ["telegram_pause_collection", { chat: -5 }, () => client.telegramPauseCollection(-5)],
  ["telegram_resume_collection", { chat: null }, () => client.telegramResumeCollection(null)],
  ["telegram_library", {}, () => client.telegramLibrary()],
  [
    "telegram_library_add",
    { reference: "@example", name: null },
    () => client.telegramLibraryAdd("@example", null),
  ],
  [
    "telegram_library_set_enabled",
    { index: 0, action: "disable" },
    () => client.telegramLibrarySetEnabled(0, "disable"),
  ],
  ["telegram_library_remove", { index: 0 }, () => client.telegramLibraryRemove(0)],
  ["telegram_dialogs", {}, () => client.telegramDialogs()],
  ["telegram_recheck", { chat: null, days: 3 }, () => client.telegramRecheck(null, 3)],
  ["telegram_backfill_deeper", { chat: -5 }, () => client.telegramBackfillDeeper(-5)],
  [
    "telegram_trim_preview",
    { percent: 25, chat: null },
    () => client.telegramTrimPreview(25, null),
  ],
  ["telegram_trim", { percent: 50, chat: -5 }, () => client.telegramTrim(50, -5)],
  ["telegram_repair", {}, () => client.telegramRepair()],
  [
    "telegram_set_media",
    { media: { enabled: true, types: ["photo"], max_file_mb: 10 } },
    () => client.telegramSetMedia({ enabled: true, types: ["photo"], max_file_mb: 10 }),
  ],
  ["telegram_import_preview", { folder: null }, () => client.telegramImportPreview(null)],
  ["telegram_import_apply", { folder: "/x" }, () => client.telegramImportApply("/x")],
];

describe("the Telegram archive client against the Tauri commands", () => {
  it.each(CALLS)("%s sends the arguments the Rust command declares", async (command, args, run) => {
    await run();
    const sent = Object.keys(args).length === 0 ? undefined : args;
    expect(invoked).toEqual([{ command, args: sent }]);
    const declared = rustCommands().get(command);
    expect(declared, `${command} is declared under src-tauri`).toBeDefined();
    expect(Object.keys(args).sort()).toEqual([...(declared ?? [])].sort());
  });

  it("covers every Telegram command the shell registers, and the shell registers every one", () => {
    const registered = [...libRs.matchAll(/commands::telegram::(?:\w+::)?(\w+),/g)].map(
      (match) => match[1] as string,
    );
    expect(registered.sort()).toEqual(CALLS.map(([command]) => command).sort());
    expect([...rustCommands().keys()].sort()).toEqual(registered.sort());
  });

  it("sends the archive choice as the tagged object the Rust enum reads", () => {
    expect(dtoRs).toContain('#[serde(tag = "kind", rename_all = "snake_case")]');
    expect(dtoRs).toMatch(
      /pub enum TelegramArchiveChoice \{\s*Path \{ path: String \},\s*Demo,\s*Default,/,
    );
  });

  it("gives the webview no way to open an address itself", () => {
    expect(linkRs).toContain("tauri_plugin_opener::open_url");
  });
});
