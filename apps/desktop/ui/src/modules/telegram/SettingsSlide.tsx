import { useEffect } from "react";

import { useT } from "@/i18n/useT";
import { useSlideActive } from "@/modules/slideContext";
import {
  chooseTelegramArchive,
  chooseTelegramFolder,
  loadTelegramArchive,
  useTelegramArchive,
} from "@/store/telegram/archive";
import { PathField } from "@/ui/controls";
import { Callout, Panel } from "@/ui/layout";

export function SettingsSlide() {
  const t = useT();
  const active = useSlideActive();
  const status = useTelegramArchive((state) => state.status);
  useEffect(() => {
    if (active) void loadTelegramArchive();
  }, [active]);

  return (
    <div className="flex flex-col gap-4" data-testid="telegram-settings">
      <Panel title={t("telegram.settings.archive")} subtitle={t("telegram.settings.archive.text")}>
        <div className="flex flex-col gap-3">
          <PathField
            label={t("telegram.settings.archive")}
            path={status?.root ?? null}
            placeholder={t("telegram.settings.notChosen")}
            changeLabel={t("telegram.settings.change")}
            onChange={() => void chooseTelegramFolder()}
            resetLabel={t("telegram.settings.useDefault")}
            onReset={() => void chooseTelegramArchive({ kind: "default" })}
            note={status ? t(`telegram.overview.source.${status.source}`) : undefined}
          />
          <div>
            <button
              type="button"
              className="btn btn-sm"
              disabled={status?.is_demo === true}
              onClick={() => void chooseTelegramArchive({ kind: "demo" })}
            >
              {t("telegram.settings.useDemo")}
            </button>
          </div>
          {status?.cloud_synced && <Callout tone="warning">{t("telegram.overview.cloud")}</Callout>}
          <p className="text-[length:var(--text-xs)] text-fg-3">{t("telegram.settings.privacy")}</p>
        </div>
      </Panel>
    </div>
  );
}
