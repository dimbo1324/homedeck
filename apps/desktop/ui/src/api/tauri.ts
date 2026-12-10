import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { openPath, revealItemInDir } from "@tauri-apps/plugin-opener";

import type { Transport } from "./transport";

export function runningInTauri(): boolean {
  return isTauri();
}

function single(selected: string | string[] | null): string | null {
  return typeof selected === "string" ? selected : null;
}

export const tauriTransport: Transport = {
  kind: "tauri",
  invoke: (command, args) => invoke(command, args),
  listen: async (event, handler) => listen(event, (message) => handler(message.payload as never)),
  pickDirectory: async () => single(await openDialog({ directory: true, multiple: false })),
  pickSaveFile: async ({ defaultPath, filterName, extensions }) =>
    single(await saveDialog({ defaultPath, filters: [{ name: filterName, extensions }] })),
  pickOpenFile: async ({ filterName, extensions }) =>
    single(await openDialog({ multiple: false, filters: [{ name: filterName, extensions }] })),
  pickOpenFiles: async ({ filterName, extensions }) => {
    const selected = await openDialog({
      multiple: true,
      filters: [{ name: filterName, extensions }],
    });
    return Array.isArray(selected) ? selected : [];
  },
  openPath: (path) => openPath(path),
  revealPath: (path) => revealItemInDir(path),
  // `over` fires on every mouse move and the UI only needs the overlay edges, so it is
  // dropped here rather than forwarded.
  onDragDrop: (handler) =>
    getCurrentWebview().onDragDropEvent((event) => {
      const payload = event.payload;
      if (payload.type === "enter") handler("enter", payload.paths);
      else if (payload.type === "leave") handler("leave", []);
      else if (payload.type === "drop") handler("drop", payload.paths);
    }),
  closeWindow: async () => {
    await invoke("quit_app");
    return true;
  },
};
