// The fixed choices of the Telegram module's upkeep and media settings, in the order the
// screens list them. They mirror the engine's own lists, which refuse anything else.
import type { TelegramMediaType, TelegramTrimShare } from "@/api/types";

export const TELEGRAM_MEDIA_TYPES: readonly TelegramMediaType[] = [
  "photo",
  "voice",
  "video_note",
  "video",
  "audio",
  "document",
  "sticker",
];

export const TELEGRAM_TRIM_SHARES: readonly TelegramTrimShare[] = [25, 50, 75];

/** The dialog kinds the screen names; anything newer reads as "other". */
const DIALOG_KINDS = ["group", "supergroup", "channel", "private", "bot"] as const;

export type DialogKindWord = (typeof DIALOG_KINDS)[number] | "other";

export function dialogKind(kind: string): DialogKindWord {
  return (DIALOG_KINDS as readonly string[]).includes(kind) ? (kind as DialogKindWord) : "other";
}
