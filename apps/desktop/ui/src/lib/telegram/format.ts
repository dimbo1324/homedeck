import type { Language } from "@/api/types";

const locale = (language: Language) => (language === "ru" ? "ru-RU" : "en-GB");

/** A moment as the person's own clock shows it, with seconds and the time zone's name:
 * `2026-12-11 14:10:03 GMT-3`. Never a bare date or time. */
export function formatMoment(unixSeconds: number, language: Language): string {
  const moment = new Date(unixSeconds * 1000);
  if (Number.isNaN(moment.getTime())) return "–";
  const parts = new Intl.DateTimeFormat(locale(language), {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hourCycle: "h23",
    timeZoneName: "short",
  }).formatToParts(moment);
  const part = (type: Intl.DateTimeFormatPartTypes) =>
    parts.find((entry) => entry.type === type)?.value ?? "";
  return `${part("year")}-${part("month")}-${part("day")} ${part("hour")}:${part("minute")}:${part("second")} ${part("timeZoneName")}`;
}

export function formatOptionalMoment(unixSeconds: number | null, language: Language): string {
  return unixSeconds === null ? "–" : formatMoment(unixSeconds, language);
}
