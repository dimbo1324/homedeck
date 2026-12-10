import type { Language } from "@/api/types";

const SECONDS_PER_MINUTE = 60;
const SECONDS_PER_HOUR = 3600;
const MS_PER_SECOND = 1000;
const SHORT_SHA_LENGTH = 8;

const pad = (value: number) => String(value).padStart(2, "0");

/** `hh:mm:ss`, always with hours, so recordings and elapsed times line up in a column. */
export function formatClock(seconds: number): string {
  const total = Math.max(0, Math.floor(Number.isFinite(seconds) ? seconds : 0));
  const hours = Math.floor(total / SECONDS_PER_HOUR);
  const minutes = Math.floor(total / SECONDS_PER_MINUTE) % SECONDS_PER_MINUTE;
  return `${pad(hours)}:${pad(minutes)}:${pad(total % SECONDS_PER_MINUTE)}`;
}

export function formatOptionalClock(seconds: number | null): string {
  return seconds === null ? "–" : formatClock(seconds);
}

/** `HH:MM:SS` of the UTC time of day; the log header names the zone. */
export function formatLogTime(unixMs: number): string {
  return new Date(unixMs).toISOString().slice(11, 19);
}

/** An ISO 8601 instant as `YYYY-MM-DD HH:MM:SS UTC`; the raw text when it does not parse. */
export function formatIsoUtc(iso: string): string {
  const moment = new Date(iso);
  if (Number.isNaN(moment.getTime())) return iso;
  const text = moment.toISOString();
  return `${text.slice(0, 10)} ${text.slice(11, 19)} UTC`;
}

export function elapsedBetween(startIso: string, endIso: string): number | null {
  const start = Date.parse(startIso);
  const end = Date.parse(endIso);
  if (Number.isNaN(start) || Number.isNaN(end)) return null;
  return Math.max(0, (end - start) / MS_PER_SECOND);
}

export function shortSha(sha: string | null): string {
  return sha === null ? "–" : sha.slice(0, SHORT_SHA_LENGTH);
}

export function formatSpeed(speed: number | null, language: Language): string {
  if (speed === null) return "–";
  const digits = new Intl.NumberFormat(language === "ru" ? "ru-RU" : "en-US", {
    maximumFractionDigits: 1,
  }).format(speed);
  return `${digits}×`;
}

export function clampPercent(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(100, Math.max(0, value));
}

export const formatPercentValue = (value: number): string => `${Math.round(clampPercent(value))}%`;

export function memoryPercent(total: number | null, available: number | null): number | null {
  if (total === null || available === null || total <= 0) return null;
  return clampPercent(((total - available) / total) * 100);
}
