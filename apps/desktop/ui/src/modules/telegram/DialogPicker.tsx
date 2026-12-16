// The account's groups and channels, to add one to the library without typing its link. The
// list comes from the running collector; nothing here talks to Telegram by itself.
import { Plus, RefreshCw } from "lucide-react";

import { useT } from "@/i18n/useT";
import { isCollecting } from "@/lib/telegram/collector";
import { dialogKind } from "@/lib/telegram/upkeep";
import { useTelegramCollector } from "@/store/telegram/collector";
import { addDialog, loadDialogs, useTelegramUpkeep } from "@/store/telegram/upkeep";
import { Badge, Callout, Panel } from "@/ui/layout";

export function DialogPicker() {
  const t = useT();
  const state = useTelegramCollector((store) => store.status?.state);
  const busy = useTelegramCollector((store) => store.busy);
  const working = useTelegramUpkeep((store) => store.working);
  const dialogs = useTelegramUpkeep((store) => store.dialogs);
  const running = isCollecting(state);

  return (
    <Panel
      title={t("telegram.dialogs.title")}
      subtitle={t("telegram.dialogs.text")}
      help="telegram.dialogs"
      actions={
        <button
          type="button"
          className="btn btn-sm"
          disabled={!running || working}
          onClick={() => void loadDialogs()}
        >
          <RefreshCw className="size-3.5" aria-hidden />
          {dialogs === null ? t("telegram.dialogs.load") : t("telegram.dialogs.reload")}
        </button>
      }
    >
      <div className="flex flex-col gap-2" data-testid="telegram-dialogs">
        {!running && <Callout tone="neutral">{t("telegram.dialogs.needCollector")}</Callout>}
        {dialogs !== null && dialogs.length === 0 && (
          <p className="text-[length:var(--text-sm)] text-fg-3">{t("telegram.dialogs.none")}</p>
        )}
        {dialogs !== null && dialogs.length > 0 && (
          <ul className="flex flex-col">
            {dialogs.map((dialog) => (
              <li
                key={dialog.chat_id}
                data-testid="telegram-dialog"
                className="flex items-center justify-between gap-3 border-t border-line py-2"
              >
                <div className="min-w-0">
                  <div className="truncate text-[length:var(--text-sm)] font-medium">
                    {dialog.title}
                  </div>
                  <div className="num truncate text-[length:var(--text-xs)] text-fg-3">
                    {dialog.reference} · {t(`telegram.dialogs.kind.${dialogKind(dialog.kind)}`)}
                  </div>
                </div>
                {dialog.in_library ? (
                  <Badge tone="success">{t("telegram.dialogs.inLibrary")}</Badge>
                ) : (
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busy || working}
                    onClick={() => void addDialog(dialog)}
                  >
                    <Plus className="size-3.5" aria-hidden />
                    {t("telegram.dialogs.add")}
                  </button>
                )}
              </li>
            ))}
          </ul>
        )}
      </div>
    </Panel>
  );
}
