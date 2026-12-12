import { Search } from "lucide-react";
import { useEffect, useRef } from "react";

import { useLanguage, useT } from "@/i18n/useT";
import { describeCommandError } from "@/lib/commandErrors";
import { formatCount } from "@/lib/format";
import { useSlideActive } from "@/modules/slideContext";
import { loadTelegramArchive, useTelegramArchive } from "@/store/telegram/archive";
import { runSearch, setSearch, useTelegramSearch } from "@/store/telegram/search";
import { Callout, EmptyState } from "@/ui/layout";
import { HelpHint } from "@/ui/HelpHint";

import { ContextPanel } from "./ContextPanel";
import { FilterBar } from "./FilterBar";
import { ResultRow } from "./ResultRow";
import { IndexBanner } from "./parts";

export function SearchSlide() {
  const t = useT();
  const language = useLanguage();
  const active = useSlideActive();
  const input = useRef<HTMLInputElement | null>(null);
  const archive = useTelegramArchive((state) => state.status);
  const index = useTelegramArchive((state) => state.index);
  const search = useTelegramSearch();
  const { page, hits, problem, terms } = search;

  useEffect(() => {
    if (active) void loadTelegramArchive();
  }, [active]);

  useEffect(() => {
    if (!active) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.code === "KeyF") {
        event.preventDefault();
        input.current?.focus();
        input.current?.select();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active]);

  const indexState = index?.state;
  const answeredWhileBuilding = page?.index.state === "building";
  useEffect(() => {
    if (answeredWhileBuilding && (indexState === "ready" || indexState === "partial")) {
      void runSearch();
    }
  }, [answeredWhileBuilding, indexState]);

  if (archive !== null && archive.chats.length === 0) {
    return (
      <div data-testid="telegram-search">
        <EmptyState
          icon={Search}
          title={t("telegram.search.noArchive")}
          text={t("telegram.search.noArchive.text")}
        />
      </div>
    );
  }

  const count = page ? formatCount(page.total, language) : "0";
  return (
    <div className="flex flex-col gap-3" data-testid="telegram-search">
      <div className="flex items-center gap-2">
        <div className="relative min-w-[200px] flex-1">
          <Search
            className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-fg-3"
            aria-hidden
          />
          <input
            ref={input}
            type="search"
            className="input pl-8"
            value={search.text}
            placeholder={t("telegram.search.placeholder")}
            aria-label={t("telegram.search.label")}
            aria-invalid={problem?.code === "query_invalid" || undefined}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => setSearch({ text: event.target.value })}
          />
        </div>
        <HelpHint topic="telegram.query" />
      </div>
      {problem?.code === "query_invalid" && (
        <Callout tone="danger">
          <span className="font-medium">{t("telegram.search.problem")}</span>
          {problem.position !== null && (
            <span> {t("telegram.search.problem.at", { position: problem.position })}</span>
          )}
          <span className="block text-fg-3">{problem.message}</span>
        </Callout>
      )}
      {problem !== null && problem.code !== "query_invalid" && (
        <Callout tone="danger">{describeCommandError(t, problem)}</Callout>
      )}
      <FilterBar />
      {page && page.index.state === "building" && <IndexBanner index={page.index} />}
      {page && page.index.state === "building" && (
        <Callout tone="warning">{t("telegram.search.incomplete")}</Callout>
      )}
      {page && (
        <div
          className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[length:var(--text-sm)] text-fg-2"
          data-testid="telegram-summary"
        >
          <span className="font-medium">
            {page.total_is_exact
              ? t("telegram.search.found", { count })
              : t("telegram.search.foundAtLeast", { count })}
          </span>
          {page.periods.map((label) => (
            <span key={label} className="num text-fg-3">
              {t("telegram.search.periodUsed", { label })}
            </span>
          ))}
          <HelpHint topic="telegram.period" />
        </div>
      )}
      {page?.searched_only_newest != null && (
        <Callout>
          {t("telegram.search.shortText", {
            rows: formatCount(page.searched_only_newest, language),
          })}
        </Callout>
      )}
      {search.searching && hits.length === 0 && (
        <p className="text-[length:var(--text-sm)] text-fg-3">{t("telegram.search.searching")}</p>
      )}
      {!search.searching && page === null && problem === null && (
        <EmptyState
          icon={Search}
          title={t("telegram.search.start")}
          text={t("telegram.search.start.text")}
        />
      )}
      {page !== null && hits.length === 0 && !search.searching && (
        <EmptyState
          icon={Search}
          title={t("telegram.search.empty")}
          text={t("telegram.search.empty.text")}
        />
      )}
      {archive?.is_demo && hits.length > 0 && (
        <p className="text-[length:var(--text-xs)] text-fg-3">{t("telegram.search.noLinkDemo")}</p>
      )}
      <ContextPanel />
      {hits.length > 0 && (
        <ul aria-label={t("telegram.search.resultsLabel")} className="flex flex-col">
          {hits.map((hit) => (
            <ResultRow key={`${hit.chat_id}:${hit.msg_id}`} hit={hit} terms={terms} />
          ))}
        </ul>
      )}
      {page !== null && hits.length < page.total && (
        <div>
          <button type="button" className="btn btn-sm" onClick={() => void runSearch(true)}>
            {t("telegram.search.more")}
          </button>
        </div>
      )}
    </div>
  );
}
