// Media downloads: off by default, only the kinds chosen, never a file above the limit. The
// collector reads these settings when it starts.
import { useState } from "react";

import type { TelegramMediaSettings, TelegramMediaType } from "@/api/types";
import { useT } from "@/i18n/useT";
import { TELEGRAM_MEDIA_TYPES } from "@/lib/telegram/upkeep";
import { saveMedia, useTelegramCollector } from "@/store/telegram/collector";
import { Switch } from "@/ui/controls";
import { Field, Panel } from "@/ui/layout";

/** The largest file the form accepts, in MiB; the engine keeps its own limit as well. */
const MAX_FILE_MB_LIMIT = 4096;

function MediaForm({ saved }: { saved: TelegramMediaSettings }) {
  const t = useT();
  const busy = useTelegramCollector((state) => state.busy);
  const [draft, setDraft] = useState<TelegramMediaSettings>(saved);
  const [limit, setLimit] = useState(String(saved.max_file_mb));
  const limitValue = Number(limit);
  const limitOk =
    Number.isInteger(limitValue) && limitValue >= 1 && limitValue <= MAX_FILE_MB_LIMIT;

  const toggle = (kind: TelegramMediaType, on: boolean) =>
    setDraft((current) => ({
      ...current,
      types: on
        ? TELEGRAM_MEDIA_TYPES.filter((type) => type === kind || current.types.includes(type))
        : current.types.filter((type) => type !== kind),
    }));

  return (
    <div className="flex max-w-[52rem] flex-col gap-3" data-testid="telegram-media">
      <Switch
        label={t("telegram.media.enabled")}
        hint={t("telegram.media.enabled.hint")}
        checked={draft.enabled}
        disabled={busy}
        onChange={(enabled) => setDraft((current) => ({ ...current, enabled }))}
      />
      <fieldset className="flex flex-wrap gap-x-4 gap-y-2" disabled={busy || !draft.enabled}>
        <legend className="eyebrow mb-1">{t("telegram.media.types")}</legend>
        {TELEGRAM_MEDIA_TYPES.map((kind) => (
          <label key={kind} className="flex items-center gap-1.5 text-[length:var(--text-sm)]">
            <input
              type="checkbox"
              checked={draft.types.includes(kind)}
              onChange={(event) => toggle(kind, event.target.checked)}
            />
            {t(`telegram.media.type.${kind}`)}
          </label>
        ))}
      </fieldset>
      <Field
        htmlFor="telegram-media-limit"
        label={t("telegram.media.limit")}
        hint={t("telegram.media.limit.hint", { max: MAX_FILE_MB_LIMIT })}
      >
        <input
          id="telegram-media-limit"
          className="input num max-w-[10rem]"
          inputMode="numeric"
          value={limit}
          disabled={busy || !draft.enabled}
          onChange={(event) => setLimit(event.target.value)}
        />
      </Field>
      <div>
        <button
          type="button"
          className="btn btn-primary btn-sm"
          disabled={busy || !limitOk}
          onClick={() => void saveMedia({ ...draft, max_file_mb: limitValue })}
        >
          {t("telegram.media.save")}
        </button>
      </div>
      <p className="text-[length:var(--text-xs)] text-fg-3">{t("telegram.media.privacy")}</p>
    </div>
  );
}

export function MediaPanel() {
  const t = useT();
  const media = useTelegramCollector((state) => state.settings?.media);
  return (
    <Panel title={t("telegram.media.title")} help="telegram.media">
      {media && <MediaForm key={JSON.stringify(media)} saved={media} />}
    </Panel>
  );
}
