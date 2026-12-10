// Window chrome state that belongs to this sitting only and is never persisted.
import { create } from "zustand";

import type { AppInfo } from "@/api/types";

export type DropTarget = "project" | "sterile" | "transcribe" | null;

interface ShellState {
  appInfo: AppInfo | null;
  mapOpen: boolean;
  focused: boolean;
  dropTarget: DropTarget;
  setMapOpen(open: boolean): void;
  setFocused(focused: boolean): void;
  setDropTarget(target: DropTarget): void;
}

export const useShell = create<ShellState>()((set) => ({
  appInfo: null,
  mapOpen: false,
  focused: false,
  dropTarget: null,
  setMapOpen: (mapOpen) => set({ mapOpen }),
  setFocused: (focused) => set({ focused }),
  setDropTarget: (dropTarget) => set({ dropTarget }),
}));
