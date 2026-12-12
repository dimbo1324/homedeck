import { X } from "lucide-react";

import { useLanguage, useT } from "@/i18n/useT";
import { cn } from "@/lib/cn";
import { formatMoment } from "@/lib/telegram/format";
import { closeContext, useTelegramSearch } from "@/store/telegram/search";
import { Badge, Panel } from "@/ui/layout";

import { MessageText } from "./MessageText";
import { LinkButtons } from "./ResultRow";

/** The messages around a result: three before, the result, three after. */
export function ContextPanel() {
  const t = useT();
  const language = useLanguage();
  const view = useTelegramSearch((state) => state.context);
  const terms = useTelegramSearch((state) => state.terms);
  if (view === null) return null;

  return (
    <Panel
      title={`${t("telegram.search.context")} · ${view.hit.chat_title}`}
      actions={
        <>
          <LinkButtons link={view.hit.link} />
          <button
            type="button"
            className="btn btn-ghost btn-sm btn-icon"
            aria-label={t("telegram.search.context.close")}
            title={t("telegram.search.context.close")}
            onClick={closeContext}
          >
            <X className="size-3.5" aria-hidden />
          </button>
        </>
      }
    >
      <div data-testid="telegram-context">
        {view.loading && (
          <p className="text-[length:var(--text-sm)] text-fg-3">
            {t("telegram.search.context.loading")}
          </p>
        )}
        {view.data && (
          <ol className="flex flex-col gap-1">
            {view.data.messages.map((message) => (
              <li
                key={message.msg_id}
                data-target={message.is_target ? "true" : undefined}
                className={cn(
                  "flex flex-col gap-0.5 rounded-[var(--radius-sm)] px-2 py-1 text-[length:var(--text-sm)]",
                  message.is_target && "bg-accent-soft",
                )}
              >
                <div className="flex flex-wrap items-center gap-2 text-[length:var(--text-xs)] text-fg-3">
                  <span className="num">{formatMoment(message.date, language)}</span>
                  {message.reply_to !== null && <Badge>{t("telegram.search.reply")}</Badge>}
                  {message.edited && <Badge>{t("telegram.search.edited")}</Badge>}
                  {message.deleted && <Badge tone="danger">{t("telegram.search.deleted")}</Badge>}
                </div>
                <MessageText text={message.text} terms={message.is_target ? terms : []} />
              </li>
            ))}
          </ol>
        )}
      </div>
    </Panel>
  );
}
