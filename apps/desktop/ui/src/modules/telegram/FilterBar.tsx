import { useT } from "@/i18n/useT";
import { cn } from "@/lib/cn";
import { PERIOD_CHOICES, type PeriodChoiceId } from "@/lib/telegram/period";
import { setCustomPeriod, setSearch, useTelegramSearch } from "@/store/telegram/search";
import { NO_CHATS, useTelegramArchive } from "@/store/telegram/archive";
import type { KnowledgeSort } from "@/api/types";
import { Callout } from "@/ui/layout";

const SORTS: ReadonlyArray<{ value: KnowledgeSort; key: "newest" | "oldest" | "relevance" }> = [
  { value: "newest", key: "newest" },
  { value: "oldest", key: "oldest" },
  { value: "relevance", key: "relevance" },
];

type Toggle = "links" | "media" | "replies" | "deleted";
const TOGGLES: ReadonlyArray<Toggle> = ["links", "media", "replies", "deleted"];

export function FilterBar() {
  const t = useT();
  const chats = useTelegramArchive((state) => state.status?.chats) ?? NO_CHATS;
  const search = useTelegramSearch();

  return (
    <div className="flex flex-col gap-2" data-testid="telegram-filters">
      <div className="flex flex-wrap items-end gap-3">
        <label className="flex flex-col gap-1">
          <span className="eyebrow">{t("telegram.search.chat")}</span>
          <select
            className="input"
            value={search.chat ?? ""}
            onChange={(event) => setSearch({ chat: event.target.value || null })}
          >
            <option value="">{t("telegram.search.chat.all")}</option>
            {chats.map((chat) => (
              <option key={chat.chat_id} value={String(chat.chat_id)}>
                {chat.title}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1">
          <span className="eyebrow">{t("telegram.search.period")}</span>
          <select
            className="input"
            value={search.periodChoice}
            onChange={(event) =>
              setSearch({
                periodChoice: event.target.value as PeriodChoiceId,
                periodRefused: false,
                periodPending: false,
                periodPreview: null,
              })
            }
          >
            {PERIOD_CHOICES.map((choice) => (
              <option key={choice.id} value={choice.id}>
                {t(choice.labelKey)}
              </option>
            ))}
          </select>
        </label>
        {search.periodChoice === "custom" && (
          <label className="flex min-w-[220px] flex-col gap-1">
            <span className="eyebrow">{t("telegram.search.period.customLabel")}</span>
            <input
              className="input"
              value={search.customPeriod}
              placeholder={t("telegram.search.period.customPlaceholder")}
              onChange={(event) => setCustomPeriod(event.target.value)}
            />
          </label>
        )}
        <label className="flex flex-col gap-1">
          <span className="eyebrow">{t("telegram.search.sort")}</span>
          <select
            className="input"
            value={search.sort}
            onChange={(event) => setSearch({ sort: event.target.value as KnowledgeSort })}
          >
            {SORTS.map((sort) => (
              <option key={sort.value} value={sort.value}>
                {t(`telegram.search.sort.${sort.key}`)}
              </option>
            ))}
          </select>
        </label>
        <div
          className="flex flex-wrap gap-1.5"
          role="group"
          aria-label={t("telegram.search.label")}
        >
          {TOGGLES.map((toggle) => (
            <button
              key={toggle}
              type="button"
              aria-pressed={search[toggle]}
              className={cn("btn btn-sm", search[toggle] && "btn-primary")}
              onClick={() => setSearch({ [toggle]: !search[toggle] })}
            >
              {t(`telegram.search.filter.${toggle}`)}
            </button>
          ))}
        </div>
      </div>
      {search.periodChoice === "custom" && search.periodRefused && (
        <Callout tone="warning">{t("telegram.search.period.refused")}</Callout>
      )}
    </div>
  );
}
