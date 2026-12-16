import { useEffect, useState } from "react";

import { useT } from "@/i18n/useT";
import { useSlideActive } from "@/modules/slideContext";
import {
  chooseTelegramArchive,
  chooseTelegramFolder,
  loadTelegramArchive,
  useTelegramArchive,
} from "@/store/telegram/archive";
import {
  clearApiHash,
  loadCollector,
  saveApiHash,
  saveApiId,
  useTelegramCollector,
} from "@/store/telegram/collector";
import { PathField } from "@/ui/controls";
import { Callout, Field, Panel } from "@/ui/layout";

import { ImportPanel } from "./ImportPanel";
import { MediaPanel } from "./MediaPanel";

export function SettingsSlide() {
  const t = useT();
  const active = useSlideActive();
  const status = useTelegramArchive((state) => state.status);
  const account = useTelegramCollector((state) => state.settings);
  const busy = useTelegramCollector((state) => state.busy);
  const [apiIdDraft, setApiId] = useState<string | null>(null);
  const apiId =
    apiIdDraft ?? (account !== null && account.api_id > 0 ? String(account.api_id) : "");
  const [apiHash, setApiHash] = useState("");
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    if (!active) return;
    void loadTelegramArchive();
    void loadCollector();
  }, [active]);

  const save = () => {
    const id = Number(apiId.trim());
    if (!Number.isInteger(id) || id <= 0) {
      setProblem(t("telegram.login.apiId.bad"));
      return;
    }
    setProblem(null);
    void (async () => {
      await saveApiId(id);
      if (apiHash.trim()) {
        await saveApiHash(apiHash.trim());
        setApiHash("");
      }
    })();
  };

  return (
    <div className="flex flex-col gap-4" data-testid="telegram-settings">
      <Panel title={t("telegram.account.title")} help="telegram.apikeys">
        <div className="flex max-w-[52rem] flex-col gap-3">
          <p className="text-[length:var(--text-sm)] text-fg-2">{t("telegram.account.text")}</p>
          {account?.credential_store_ok === false && (
            <Callout tone="warning">{t("telegram.login.storeMissing")}</Callout>
          )}
          {problem !== null && (
            <p className="text-[length:var(--text-sm)] text-danger" role="alert">
              {problem}
            </p>
          )}
          <div className="grid gap-3 sm:grid-cols-2">
            <Field
              htmlFor="telegram-settings-api-id"
              label={t("telegram.login.apiId")}
              hint={t("telegram.login.apiId.hint")}
            >
              <input
                id="telegram-settings-api-id"
                className="input num"
                inputMode="numeric"
                autoComplete="off"
                value={apiId}
                onChange={(event) => setApiId(event.target.value)}
                disabled={busy}
              />
            </Field>
            <Field
              htmlFor="telegram-settings-api-hash"
              label={t("telegram.login.apiHash")}
              hint={
                account?.api_hash_stored
                  ? t("telegram.login.keysStored")
                  : t("telegram.login.apiHash.hint")
              }
            >
              <input
                id="telegram-settings-api-hash"
                className="input num"
                type="password"
                autoComplete="off"
                value={apiHash}
                onChange={(event) => setApiHash(event.target.value)}
                disabled={busy}
              />
            </Field>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button type="button" className="btn btn-primary" disabled={busy} onClick={save}>
              {account?.api_hash_stored ? t("telegram.account.save") : t("telegram.login.saveKeys")}
            </button>
            {account?.api_hash_stored === true && (
              <button
                type="button"
                className="btn btn-sm"
                disabled={busy}
                onClick={() => void clearApiHash()}
              >
                {t("telegram.login.forgetKeys")}
              </button>
            )}
          </div>
        </div>
      </Panel>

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

      <MediaPanel />
      <ImportPanel />
    </div>
  );
}
