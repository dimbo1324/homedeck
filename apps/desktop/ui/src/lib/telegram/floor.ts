import type { Translate } from "@/i18n/translate";

/** The archive's own word for why the oldest messages of a chat are gone, in a sentence. */
export function floorText(t: Translate, reason: string): string {
  const trim = /^manual_trim_(\d+)$/.exec(reason);
  if (trim) return t("telegram.floor.manual_trim", { percent: trim[1] ?? "" });
  if (reason === "disk") return t("telegram.floor.disk");
  if (reason === "manual_delete") return t("telegram.floor.manual_delete");
  return t("telegram.floor.other", { reason });
}
