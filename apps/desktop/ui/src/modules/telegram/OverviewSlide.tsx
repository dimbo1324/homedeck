import { Archive, Search } from "lucide-react";
import { useEffect } from "react";

import { useLanguage, useT } from "@/i18n/useT";
import { describeCommandError } from "@/lib/commandErrors";
import { formatBytes, formatCount } from "@/lib/format";
import { formatOptionalMoment } from "@/lib/telegram/format";
import { useSlideActive } from "@/modules/slideContext";
import { navigate } from "@/store/navigation";
import { loadTelegramArchive, useTelegramArchive } from "@/store/telegram/archive";
import { loadCollector } from "@/store/telegram/collector";
import { Badge, Callout, EmptyState, Panel, Stat, StatRow } from "@/ui/layout";

import { CollectorPanel } from "./CollectorPanel";
import { ArchiveChoices, IndexBanner } from "./parts";

export function OverviewSlide() {
  const t = useT();
  const language = useLanguage();
  const active = useSlideActive();
  const status = useTelegramArchive((state) => state.status);
  const failed = useTelegramArchive((state) => state.failed);
  const index = useTelegramArchive((state) => state.index);

  useEffect(() => {
    if (!active) return;
    void loadTelegramArchive();
    void loadCollector();
  }, [active]);

  if (failed !== null && status === null) {
    return (
      <Callout tone="danger">
        {t("telegram.failed")} {describeCommandError(t, failed)}
      </Callout>
    );
  }
  if (status === null) {
    return <p className="text-[length:var(--text-sm)] text-fg-3">{t("telegram.loading")}</p>;
  }

  const chats = status.chats;
  if (chats.length === 0) {
    return (
      <div className="flex flex-col gap-4" data-testid="telegram-overview">
        <EmptyState
          icon={Archive}
          title={t("telegram.overview.noArchive")}
          text={
            status.exists
              ? `${t("telegram.overview.noChats")} ${t("telegram.overview.noArchive.text")}`
              : `${t("telegram.overview.noArchive.text")} ${t("telegram.overview.missing", { path: status.root })}`
          }
          action={<ArchiveChoices />}
        />
        <CollectorPanel />
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4" data-testid="telegram-overview">
      <CollectorPanel />
      {status.is_demo && <Callout tone="accent">{t("telegram.overview.demoNote")}</Callout>}
      {status.cloud_synced && <Callout tone="warning">{t("telegram.overview.cloud")}</Callout>}
      {status.unreadable_chats > 0 && (
        <Callout tone="warning">
          {t("telegram.overview.unreadable", { count: status.unreadable_chats })}
        </Callout>
      )}
      <Panel
        title={t("telegram.overview.folder")}
        help="telegram.demo"
        actions={
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => navigate("telegram", "search")}
          >
            <Search className="size-3.5" aria-hidden />
            {t("telegram.overview.goSearch")}
          </button>
        }
      >
        <div className="flex flex-col gap-3">
          <div className="flex min-w-0 items-center gap-2">
            <span
              className="num selectable min-w-0 truncate text-[length:var(--text-sm)]"
              title={status.root}
            >
              {status.root}
            </span>
            <Badge tone={status.is_demo ? "accent" : "neutral"}>
              {t(`telegram.overview.source.${status.source}`)}
            </Badge>
          </div>
          <StatRow>
            <Stat
              label={t("telegram.overview.stat.chats")}
              value={formatCount(chats.length, language)}
            />
            <Stat
              label={t("telegram.overview.stat.records")}
              value={formatCount(status.records, language)}
            />
            <Stat
              label={t("telegram.overview.stat.size")}
              value={formatBytes(status.bytes, language)}
            />
          </StatRow>
          <IndexBanner index={index} />
        </div>
      </Panel>
      <Panel title={t("telegram.overview.chats")}>
        <div className="overflow-x-auto">
          <table
            className="w-full text-[length:var(--text-sm)]"
            aria-label={t("telegram.overview.chats")}
          >
            <thead>
              <tr className="text-left">
                <th className="eyebrow px-2 py-1">{t("telegram.overview.col.chat")}</th>
                <th className="eyebrow px-2 py-1 text-right">
                  {t("telegram.overview.col.records")}
                </th>
                <th className="eyebrow px-2 py-1">{t("telegram.overview.col.oldest")}</th>
                <th className="eyebrow px-2 py-1">{t("telegram.overview.col.newest")}</th>
              </tr>
            </thead>
            <tbody>
              {chats.map((chat) => (
                <tr key={chat.chat_id} data-testid="telegram-chat" className="border-t border-line">
                  <td className="px-2 py-1.5 font-medium">{chat.title}</td>
                  <td className="num px-2 py-1.5 text-right">
                    {formatCount(chat.records, language)}
                  </td>
                  <td className="num px-2 py-1.5">
                    {chat.oldest === null
                      ? t("telegram.overview.noMessages")
                      : formatOptionalMoment(chat.oldest, language)}
                  </td>
                  <td className="num px-2 py-1.5">
                    {chat.newest === null
                      ? t("telegram.overview.noMessages")
                      : formatOptionalMoment(chat.newest, language)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Panel>
    </div>
  );
}
