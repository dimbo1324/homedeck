// Words about the collector's state that several screens need.
import type { TelegramCollectorState } from "@/api/types";

/** The collector is signed in and holds the archive: it can list dialogs and recheck. */
export function isCollecting(state: TelegramCollectorState | null | undefined): boolean {
  return state === "running" || state === "paused";
}
