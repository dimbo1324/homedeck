// Dev-only browser backend. Loaded by `bootstrap.ts` behind `import.meta.env.DEV`, so it
// never reaches a production bundle; tests use it directly with per-command overrides.
import type { Transport, Unlisten } from "../transport";
import type { DragDropPhase } from "../types";
import {
  type Args,
  baseName,
  type MockContext,
  type MockHandler,
  type MockHandlers,
} from "./context";
import { defaultConfig, MOCK_DESKTOP, MOCK_MEDIA_FILES, MOCK_PROJECT } from "./fixtures";
import { appHandlers } from "./handlers/app";
import { assistantHandlers } from "./handlers/assistant";
import { diskHandlers } from "./handlers/disk";
import { inspectHandlers } from "./handlers/inspect";
import { inventoryHandlers } from "./handlers/inventory";
import { knowledgeHandlers } from "./handlers/knowledge";
import { packHandlers } from "./handlers/pack";
import { singleFileHandlers } from "./handlers/singleFile";
import { systemHandlers } from "./handlers/system";
import { telegramHandlers } from "./handlers/telegram";
import { transcribeHandlers } from "./handlers/transcribe";

export type { MockHandler } from "./context";

export interface MockOptions {
  overrides?: Record<string, MockHandler>;
  /** Milliseconds between simulated progress events. */
  tickMs?: number;
  rarTool?: string | null;
  pickDirectory?: () => string | null;
  pickSaveFile?: (defaultPath: string) => string | null;
  pickOpenFiles?: () => string[];
}

export interface MockTransport extends Transport {
  readonly calls: { command: string; args: Args }[];
  /** Every path handed to the file manager. */
  readonly revealed: string[];
  /** The mock's own answer to a command, for an override that only adds to it. */
  answer(command: string, args?: Args): unknown;
  emit(event: string, payload: unknown): void;
  dragDrop(phase: DragDropPhase, paths: string[]): void;
}

const DEFAULT_TICK_MS = 140;

export function createMockTransport(options: MockOptions = {}): MockTransport {
  const listeners = new Map<string, Set<(payload: unknown) => void>>();
  const dropHandlers = new Set<(phase: DragDropPhase, paths: string[]) => void>();
  const calls: { command: string; args: Args }[] = [];
  const revealed: string[] = [];

  const emit = (event: string, payload: unknown) => {
    for (const handler of listeners.get(event) ?? []) handler(payload);
  };
  const context: MockContext = {
    emit,
    tickMs: options.tickMs ?? DEFAULT_TICK_MS,
    settings: { current: defaultConfig() },
    rarTool: options.rarTool ?? null,
  };
  const handlers: MockHandlers = {
    ...appHandlers(context),
    ...packHandlers(context),
    ...singleFileHandlers(context),
    ...systemHandlers(context),
    ...diskHandlers(context),
    ...inspectHandlers(),
    ...inventoryHandlers(context),
    ...knowledgeHandlers(),
    ...transcribeHandlers(context),
    ...telegramHandlers(context),
    ...assistantHandlers(context),
  };
  const answer = (command: string, args: Args = {}) => {
    const handler = handlers[command];
    if (!handler) throw { message: `The mock backend has no command named ${command}` };
    return handler(args);
  };

  return {
    kind: "mock",
    calls,
    revealed,
    answer,
    emit,
    dragDrop: (phase, paths) => {
      for (const handler of dropHandlers) handler(phase, paths);
    },
    async invoke<T>(command: string, args: Args = {}): Promise<T> {
      calls.push({ command, args });
      const override = options.overrides?.[command];
      return (await (override ? override(args) : answer(command, args))) as T;
    },
    async listen<T>(event: string, handler: (payload: T) => void): Promise<Unlisten> {
      const set = listeners.get(event) ?? new Set();
      const wrapped = handler as (payload: unknown) => void;
      set.add(wrapped);
      listeners.set(event, set);
      return () => set.delete(wrapped);
    },
    pickDirectory: async () => (options.pickDirectory ? options.pickDirectory() : MOCK_PROJECT),
    pickSaveFile: async ({ defaultPath }) =>
      options.pickSaveFile
        ? options.pickSaveFile(defaultPath)
        : `${MOCK_DESKTOP}\\${baseName(defaultPath)}`,
    pickOpenFile: async () => `${MOCK_DESKTOP}\\homedeck-settings.json`,
    pickOpenFiles: async () =>
      options.pickOpenFiles ? options.pickOpenFiles() : MOCK_MEDIA_FILES.slice(0, 3),
    openPath: async () => undefined,
    revealPath: async (path) => {
      revealed.push(path);
    },
    onDragDrop: async (handler) => {
      dropHandlers.add(handler);
      return () => dropHandlers.delete(handler);
    },
    closeWindow: async () => false,
  };
}
