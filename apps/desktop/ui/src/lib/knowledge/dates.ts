// Dates of a note's validity as the editor shows them: a calendar day in the person's own
// zone, kept as UTC seconds. `from` is the start of its day, `to` the last second of it.
const SECONDS_PER_DAY = 86_400;
const MS_PER_SECOND = 1000;

const pad = (value: number) => String(value).padStart(2, "0");

/** `YYYY-MM-DD` of a moment in the local zone; empty for none. */
export function dayOf(seconds: number | null): string {
  if (seconds === null) return "";
  const date = new Date(seconds * MS_PER_SECOND);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

/** The first second of a local day, or `null` for an empty or malformed field. */
export function startOfDay(day: string): number | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day.trim());
  if (!match) return null;
  const [, year, month, date] = match.map(Number);
  const moment = new Date(year ?? 0, (month ?? 1) - 1, date ?? 1).getTime() / MS_PER_SECOND;
  return Number.isFinite(moment) ? Math.floor(moment) : null;
}

/** The last second of a local day, or `null`. */
export function endOfDay(day: string): number | null {
  const start = startOfDay(day);
  return start === null ? null : start + SECONDS_PER_DAY - 1;
}
