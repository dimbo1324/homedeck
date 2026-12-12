import { Copy, ExternalLink, MessagesSquare } from "lucide-react";

import type { KnowledgeHit } from "@/api/types";
import { useLanguage, useT } from "@/i18n/useT";
import { copyLink, openLink } from "@/lib/telegram/links";
import { formatMoment } from "@/lib/telegram/format";
import { openContext } from "@/store/telegram/search";
import { Badge } from "@/ui/layout";

import { MessageText } from "./MessageText";

export function LinkButtons({ link }: { link: string | null }) {
  const t = useT();
  if (link === null) return null;
  return (
    <>
      <button type="button" className="btn btn-ghost btn-sm" onClick={() => openLink(link)}>
        <ExternalLink className="size-3.5" aria-hidden />
        {t("telegram.search.openInTelegram")}
      </button>
      <button type="button" className="btn btn-ghost btn-sm" onClick={() => void copyLink(link)}>
        <Copy className="size-3.5" aria-hidden />
        {t("telegram.search.copyLink")}
      </button>
    </>
  );
}

export function ResultRow({ hit, terms }: { hit: KnowledgeHit; terms: string[] }) {
  const t = useT();
  const language = useLanguage();
  return (
    <li
      className="flex flex-col gap-1 border-b border-line py-2 text-[length:var(--text-sm)]"
      data-testid="telegram-result"
    >
      <div className="flex flex-wrap items-center gap-2 text-[length:var(--text-xs)] text-fg-3">
        <span className="num">{formatMoment(hit.date, language)}</span>
        <span className="font-medium text-fg-2">{hit.chat_title}</span>
        {hit.reply_to !== null && <Badge>{t("telegram.search.reply")}</Badge>}
        {hit.edited && <Badge>{t("telegram.search.edited")}</Badge>}
        {hit.deleted && <Badge tone="danger">{t("telegram.search.deleted")}</Badge>}
        {hit.media_type !== null && (
          <Badge tone="accent">{t("telegram.search.media", { kind: hit.media_type })}</Badge>
        )}
      </div>
      <MessageText text={hit.text} terms={terms} />
      <div className="flex flex-wrap items-center gap-1">
        <button
          type="button"
          className="btn btn-ghost btn-sm"
          onClick={() => void openContext(hit)}
        >
          <MessagesSquare className="size-3.5" aria-hidden />
          {t("telegram.search.showContext")}
        </button>
        <LinkButtons link={hit.link} />
      </div>
    </li>
  );
}
