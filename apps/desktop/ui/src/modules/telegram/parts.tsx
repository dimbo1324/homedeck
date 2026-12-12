import { FlaskConical, FolderOpen } from "lucide-react";

import type { KnowledgeIndexStatus } from "@/api/types";
import { useLanguage, useT } from "@/i18n/useT";
import { formatCount } from "@/lib/format";
import { chooseTelegramArchive, chooseTelegramFolder } from "@/store/telegram/archive";
import { Callout, ProgressBar } from "@/ui/layout";

/** How far the search index has come, in words, with a bar while it is being built. */
export function IndexBanner({ index }: { index: KnowledgeIndexStatus | null }) {
  const t = useT();
  const language = useLanguage();
  if (index === null || index.state === "idle") {
    return <Callout>{t("telegram.index.idle")}</Callout>;
  }
  const indexed = formatCount(index.indexed, language);
  switch (index.state) {
    case "building":
      return (
        <div className="flex flex-col gap-1.5" data-testid="telegram-index">
          <Callout tone="warning">
            {t("telegram.index.building", { indexed, total: formatCount(index.total, language) })}
          </Callout>
          <ProgressBar
            value={index.total > 0 ? (index.indexed / index.total) * 100 : null}
            label={t("telegram.index.building", {
              indexed,
              total: formatCount(index.total, language),
            })}
          />
        </div>
      );
    case "partial":
      return (
        <div data-testid="telegram-index">
          <Callout tone="warning">{t("telegram.index.partial")}</Callout>
        </div>
      );
    case "error":
      return (
        <div data-testid="telegram-index">
          <Callout tone="danger">{t("telegram.index.error")}</Callout>
        </div>
      );
    default:
      return (
        <div data-testid="telegram-index">
          <Callout tone="success">{t("telegram.index.ready", { indexed })}</Callout>
        </div>
      );
  }
}

/** The two ways to get an archive on screen: the demo, or a folder of the person's own. */
export function ArchiveChoices() {
  const t = useT();
  return (
    <div className="flex flex-wrap items-center justify-center gap-2">
      <button
        type="button"
        className="btn btn-primary"
        onClick={() => void chooseTelegramArchive({ kind: "demo" })}
      >
        <FlaskConical className="size-3.5" aria-hidden />
        {t("telegram.overview.openDemo")}
      </button>
      <button type="button" className="btn" onClick={() => void chooseTelegramFolder()}>
        <FolderOpen className="size-3.5" aria-hidden />
        {t("telegram.overview.chooseFolder")}
      </button>
    </div>
  );
}
