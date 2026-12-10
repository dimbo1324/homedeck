// What the host window offers besides commands: dialogs, the opener and drag-and-drop.
import { transport, type Unlisten } from "../transport";
import type { DragDropPhase, SingleFileFormat } from "../types";

export const pickDirectory = (): Promise<string | null> => transport().pickDirectory();

export function pickArchiveDestination(
  defaultPath: string,
  extension: string,
): Promise<string | null> {
  return transport().pickSaveFile({
    defaultPath,
    filterName: `${extension.toUpperCase()} archive`,
    extensions: [extension],
  });
}

export function pickSingleFileDestination(
  defaultPath: string,
  format: SingleFileFormat,
): Promise<string | null> {
  return transport().pickSaveFile({
    defaultPath,
    filterName: format === "md" ? "Markdown" : "Text",
    extensions: [format],
  });
}

export function pickSettingsDestination(): Promise<string | null> {
  return transport().pickSaveFile({
    defaultPath: "homedeck-settings.json",
    filterName: "Settings",
    extensions: ["json"],
  });
}

export function pickSettingsSource(): Promise<string | null> {
  return transport().pickOpenFile({ filterName: "Settings", extensions: ["json"] });
}

export const MEDIA_EXTENSIONS = [
  "mp3",
  "wav",
  "m4a",
  "flac",
  "ogg",
  "opus",
  "aac",
  "wma",
  "mp4",
  "mkv",
  "mov",
  "avi",
  "webm",
  "m4v",
] as const;

export function pickMediaFiles(): Promise<string[]> {
  return transport().pickOpenFiles({
    filterName: "Audio and video",
    extensions: [...MEDIA_EXTENSIONS],
  });
}

export function pickHotwordsFile(): Promise<string | null> {
  return transport().pickOpenFile({ filterName: "Text", extensions: ["txt"] });
}

/** The webview receives only the dropped path; it still cannot read what is there. */
export function onWindowDragDrop(
  handler: (phase: DragDropPhase, paths: string[]) => void,
): Promise<Unlisten> {
  return transport().onDragDrop(handler);
}

export const closeAppWindow = (): Promise<boolean> => transport().closeWindow();
export const openResultLocation = (path: string): Promise<void> => transport().revealPath(path);
export const openFile = (path: string): Promise<void> => transport().openPath(path);
