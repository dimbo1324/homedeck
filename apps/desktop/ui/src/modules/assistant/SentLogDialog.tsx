import { useEffect, useRef, useState } from "react";

import { assistantSentLog } from "@/api/client";
import type { AssistantBlock, AssistantSentEntry } from "@/api/types";
import { useT } from "@/i18n/useT";
import { reportError } from "@/store/toasts";
import { Dialog } from "@/ui/Dialog";

function textOf(block: AssistantBlock): string {
  switch (block.type) {
    case "text":
      return block.text;
    case "tool_call":
      return `→ ${block.name} ${JSON.stringify(block.arguments)}`;
    case "tool_result":
      return `← ${block.content}`;
  }
}

/** Every request body of one conversation, as it left this computer, without the key. */
export function SentLogDialog({
  conversationId,
  onClose,
}: {
  conversationId: string;
  onClose(): void;
}) {
  const t = useT();
  const close = useRef<HTMLButtonElement | null>(null);
  const [entries, setEntries] = useState<AssistantSentEntry[] | null>(null);

  useEffect(() => {
    let current = true;
    assistantSentLog(conversationId)
      .then((found) => current && setEntries(found))
      .catch((error: unknown) => {
        if (current) reportError("assistant.sent.title", error);
        if (current) setEntries([]);
      });
    return () => {
      current = false;
    };
  }, [conversationId]);

  return (
    <Dialog
      title={t("assistant.sent.title")}
      initialFocus={close}
      onClose={onClose}
      footer={
        <button ref={close} type="button" className="btn" onClick={onClose}>
          {t("assistant.sent.close")}
        </button>
      }
    >
      <div className="flex max-h-[60vh] flex-col gap-3 overflow-auto" data-testid="assistant-sent">
        <p className="text-[length:var(--text-sm)] text-fg-2">{t("assistant.sent.lede")}</p>
        {entries !== null && entries.length === 0 && (
          <p className="text-[length:var(--text-sm)] text-fg-3">{t("assistant.sent.none")}</p>
        )}
        {entries?.map((entry) => (
          <details key={entry.n} className="rounded-[var(--radius-sm)] border border-line p-2">
            <summary className="cursor-pointer text-[length:var(--text-sm)] font-medium">
              {t("assistant.sent.request", { n: entry.n, model: entry.request.model })}
            </summary>
            <div className="mt-2 flex flex-col gap-2 text-[length:var(--text-xs)]">
              <p className="font-medium">{t("assistant.sent.system")}</p>
              <pre className="whitespace-pre-wrap break-words text-fg-2">
                {entry.request.system}
              </pre>
              <p className="font-medium">{t("assistant.sent.messages")}</p>
              {entry.request.messages.map((message, index) => (
                <div key={index}>
                  <span className="text-fg-3">{message.role}</span>
                  <pre className="whitespace-pre-wrap break-words">
                    {message.blocks.map(textOf).join("\n")}
                  </pre>
                </div>
              ))}
              <p className="text-fg-3">
                {t("assistant.sent.tools", {
                  names: entry.request.tools.map((tool) => tool.name).join(", "),
                })}
              </p>
            </div>
          </details>
        ))}
      </div>
    </Dialog>
  );
}
