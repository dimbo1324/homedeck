import { beforeEach, describe, expect, it } from "vitest";

import { transcribeUpdateCheck } from "@/api/mock/fixtures";
import { setTransport, type Transport } from "@/api/transport";

import * as client from "./transcribe";

import compareRs from "../../../../src-tauri/src/commands/transcribe/compare.rs?raw";
import modRs from "../../../../src-tauri/src/commands/transcribe/mod.rs?raw";
import runRs from "../../../../src-tauri/src/commands/transcribe/run.rs?raw";
import updatesRs from "../../../../src-tauri/src/commands/transcribe/updates.rs?raw";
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

const RUST_SOURCES = [modRs, runRs, compareRs, updatesRs];

/** Each `#[tauri::command]` of the module and the JavaScript names of its arguments. */
function rustCommands(): Map<string, string[]> {
  const commands = new Map<string, string[]>();
  const pattern =
    /#\[tauri::command\]\s*pub\s+(?:async\s+)?fn\s+(\w+)(?:<[^>]*>)?\(([\s\S]*?)\)\s*->/g;
  for (const source of RUST_SOURCES) {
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

function rustEvents(): string[] {
  return [...modRs.matchAll(/pub const \w*EVENT: &str = "([^"]+)";/g)].map(
    (match) => match[1] as string,
  );
}

const check = transcribeUpdateCheck();

const CALLS: Array<[string, Record<string, unknown>, () => Promise<unknown>]> = [
  ["transcribe_load_settings", {}, () => client.transcribeLoadSettings()],
  [
    "transcribe_save_settings",
    { settings: "S" },
    () => client.transcribeSaveSettings("S" as never),
  ],
  ["transcribe_status", { toolsDir: "T" }, () => client.transcribeStatus("T")],
  [
    "transcribe_discover",
    { inputs: ["a"], recursive: true, track: 2, toolsDir: "T" },
    () => client.transcribeDiscover(["a"], true, 2, "T"),
  ],
  ["transcribe_plan", { options: "O" }, () => client.transcribePlan("O" as never)],
  ["start_transcription", { options: "O" }, () => client.startTranscription("O" as never)],
  ["cancel_transcribe_run", { runId: "r" }, () => client.cancelTranscribeRun("r")],
  ["start_model_comparison", { options: "C" }, () => client.startModelComparison("C" as never)],
  ["check_transcribe_updates", { toolsDir: "T" }, () => client.checkTranscribeUpdates("T")],
  [
    "start_transcribe_update",
    { check, selection: "S", toolsDir: "T" },
    () => client.startTranscribeUpdate(check, "S" as never, "T"),
  ],
  [
    "rollback_transcribe_component",
    { target: "G", toolsDir: "T" },
    () => client.rollbackTranscribeComponent("G" as never, "T"),
  ],
  [
    "add_local_transcribe_model",
    { entry: "E", toolsDir: "T" },
    () => client.addLocalTranscribeModel("E" as never, "T"),
  ],
  [
    "remove_local_transcribe_model",
    { id: "i", toolsDir: "T" },
    () => client.removeLocalTranscribeModel("i", "T"),
  ],
];

describe("the Transcription client against the Tauri commands", () => {
  it.each(CALLS)("%s sends the arguments the Rust command declares", async (command, args, run) => {
    await run();
    const sent = Object.keys(args).length === 0 ? undefined : args;
    expect(invoked).toEqual([{ command, args: sent }]);
    const declared = rustCommands().get(command);
    expect(declared, `${command} is declared under src-tauri`).toBeDefined();
    expect(Object.keys(args).sort()).toEqual([...(declared ?? [])].sort());
  });

  it("covers every transcription command the shell registers", () => {
    const registered = [...libRs.matchAll(/commands::transcribe::(?:\w+::)?(\w+),/g)].map(
      (match) => match[1] as string,
    );
    expect(registered.sort()).toEqual(CALLS.map(([command]) => command).sort());
    expect([...rustCommands().keys()].sort()).toEqual(registered.sort());
  });

  it("listens to exactly the events the shell emits", async () => {
    const noop = () => {};
    await Promise.all([
      client.onTranscribeEvent(noop),
      client.onTranscribeResources(noop),
      client.onTranscribeFinished(noop),
      client.onTranscribeCompare(noop),
      client.onTranscribeCompareFinished(noop),
      client.onTranscribeUpdate(noop),
      client.onTranscribeUpdateFinished(noop),
    ]);
    expect([...listened].sort()).toEqual(rustEvents().sort());
  });
});
