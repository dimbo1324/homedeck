import { X } from "lucide-react";
import { useEffect, useState } from "react";

import { knowledgeContext } from "@/api/client";
import type { KnowledgeContext } from "@/api/types";
import { useLanguage, useT } from "@/i18n/useT";
import { cn } from "@/lib/cn";
import { formatMoment } from "@/lib/telegram/format";
import { Panel } from "@/ui/layout";

import type { SourceKey } from "./AnswerView";

/** A cited message with the ones around it, as plain text, from the local archive. */
export function SourcePanel({ source, onClose }: { source: SourceKey; onClose(): void }) {
  const t = useT();
  const language = useLanguage();
  const key = `${source.chatId}:${source.msgId}`;
  const [result, setResult] = useState<{ key: string; context: KnowledgeContext | null } | null>(
    null,
  );

  useEffect(() => {
    let current = true;
    knowledgeContext(source.chatId, source.msgId, 2, 2)
      .then((found) => current && setResult({ key, context: found }))
      .catch(() => current && setResult({ key, context: null }));
    return () => {
      current = false;
    };
  }, [key, source.chatId, source.msgId]);

  const settled = result?.key === key ? result : null;
  const context = settled?.context ?? null;
  const state = settled === null ? "loading" : context ? "ready" : "missing";

  return (
    <Panel
      title={`${t("assistant.source.title")}${context ? ` · ${context.chat_title}` : ""}`}
      help="assistant.sources"
      actions={
        <button
          type="button"
          className="btn btn-ghost btn-sm btn-icon"
          aria-label={t("assistant.source.close")}
          title={t("assistant.source.close")}
          onClick={onClose}
        >
          <X className="size-3.5" aria-hidden />
        </button>
      }
    >
      <div data-testid="assistant-source">
        {state === "loading" && (
          <p className="text-[length:var(--text-sm)] text-fg-3">{t("assistant.source.loading")}</p>
        )}
        {state === "missing" && (
          <p className="text-[length:var(--text-sm)] text-fg-3">{t("assistant.source.missing")}</p>
        )}
        {state === "ready" && context && (
          <ol className="flex flex-col gap-1">
            {context.messages.map((message) => (
              <li
                key={message.msg_id}
                data-target={message.is_target ? "true" : undefined}
                className={cn(
                  "flex flex-col gap-0.5 rounded-[var(--radius-sm)] px-2 py-1 text-[length:var(--text-sm)]",
                  message.is_target && "bg-accent-soft",
                )}
              >
                <span className="num text-[length:var(--text-xs)] text-fg-3">
                  {formatMoment(message.date, language)}
                </span>
                <span className="whitespace-pre-wrap break-words">{message.text}</span>
              </li>
            ))}
          </ol>
        )}
      </div>
    </Panel>
  );
}
