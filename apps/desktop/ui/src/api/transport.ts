import type { DragDropPhase } from "./types";

export type Unlisten = () => void;

export interface SaveFileOptions {
  defaultPath: string;
  filterName: string;
  extensions: string[];
}

export interface OpenFileOptions {
  filterName: string;
  extensions: string[];
}

/**
 * Everything the frontend may ask of the host. The Tauri implementation forwards to
 * commands and plugins; the dev-only mock answers in the browser. Nothing outside
 * `src/api/` sees which one is active.
 */
export interface Transport {
  readonly kind: "tauri" | "mock";
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
  listen<T>(event: string, handler: (payload: T) => void): Promise<Unlisten>;
  pickDirectory(): Promise<string | null>;
  pickSaveFile(options: SaveFileOptions): Promise<string | null>;
  pickOpenFile(options: OpenFileOptions): Promise<string | null>;
  pickOpenFiles(options: OpenFileOptions): Promise<string[]>;
  openPath(path: string): Promise<void>;
  revealPath(path: string): Promise<void>;
  onDragDrop(handler: (phase: DragDropPhase, paths: string[]) => void): Promise<Unlisten>;
  /** Resolves false where the host has no window to close (the browser mock). */
  closeWindow(): Promise<boolean>;
}

let active: Transport | null = null;

export function setTransport(transport: Transport): void {
  active = transport;
}

export function transport(): Transport {
  if (!active) throw new Error("The backend transport was used before it was initialised.");
  return active;
}

export function transportKind(): Transport["kind"] | null {
  return active?.kind ?? null;
}
