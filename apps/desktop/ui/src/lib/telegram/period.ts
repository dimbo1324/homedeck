import type { TranslationKey } from "@/i18n/translate";

/** What the period filter offers. The text of each is what the backend's period parser reads. */
export const PERIOD_CHOICES = [
  { id: "any", value: null, labelKey: "telegram.search.period.any" },
  { id: "today", value: "today", labelKey: "telegram.search.period.today" },
  { id: "yesterday", value: "yesterday", labelKey: "telegram.search.period.yesterday" },
  { id: "7d", value: "7d", labelKey: "telegram.search.period.7d" },
  { id: "30d", value: "30d", labelKey: "telegram.search.period.30d" },
  { id: "last week", value: "last week", labelKey: "telegram.search.period.lastWeek" },
  { id: "custom", value: null, labelKey: "telegram.search.period.custom" },
] as const satisfies ReadonlyArray<{
  id: string;
  value: string | null;
  labelKey: TranslationKey;
}>;

export type PeriodChoiceId = (typeof PERIOD_CHOICES)[number]["id"];

export function periodText(choice: PeriodChoiceId, custom: string): string | null {
  if (choice === "any") return null;
  if (choice === "custom") return custom.trim() === "" ? null : custom.trim();
  return choice;
}
