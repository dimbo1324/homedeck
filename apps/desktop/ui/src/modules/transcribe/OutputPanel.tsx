import type { TranscribeOutputFormat } from "@/api/types";
import { useLanguage, useT } from "@/i18n/useT";
import { formatBytes } from "@/lib/format";
import { warningText } from "@/lib/transcribe/codes";
import { MAX_PARALLEL, MIN_PARALLEL, parallelWithinRange } from "@/lib/transcribe/options";
import { chooseDestination, patchSettings, useTranscribeSetup } from "@/store/transcribe/setup";
import { PathField, Switch } from "@/ui/controls";
import { Callout, Field, Panel } from "@/ui/layout";

import { Check, NumberField } from "./fields";

const FORMATS: ReadonlyArray<TranscribeOutputFormat> = ["markdown", "text", "pdf", "json"];

function Forecast() {
  const t = useT();
  const language = useLanguage();
  const plan = useTranscribeSetup((state) => state.plan);
  const planning = useTranscribeSetup((state) => state.planning);
  if (!plan) return null;
  const { forecast } = plan;
  return (
    <div className="flex flex-col gap-2" data-testid="transcribe-forecast">
      <p className="num text-[length:var(--text-xs)] text-fg-3">
        {t("transcribe.forecast", {
          needed: formatBytes(forecast.needed_bytes, language),
          available:
            forecast.available_bytes === null
              ? "–"
              : formatBytes(forecast.available_bytes, language),
        })}
        {planning && ` · ${t("transcribe.planning")}`}
      </p>
      {!forecast.fits && <Callout tone="warning">{t("transcribe.forecast.tooMuch")}</Callout>}
      {plan.warnings.map((warning) => (
        <Callout key={warning} tone="warning">
          {warningText(t, warning)}
        </Callout>
      ))}
    </div>
  );
}

export function OutputPanel() {
  const t = useT();
  const settings = useTranscribeSetup((state) => state.settings);
  const plan = useTranscribeSetup((state) => state.plan);
  const automaticThreads = settings.threads_per_job === null;

  const toggleFormat = (format: TranscribeOutputFormat, on: boolean) => {
    const next = FORMATS.filter((entry) =>
      entry === format ? on : settings.formats.includes(entry),
    );
    if (next.length > 0) patchSettings({ formats: next });
  };

  return (
    <Panel title={t("transcribe.output.title")}>
      <Field label={t("transcribe.formats")} help="transcribe.formats">
        <div className="flex flex-wrap gap-x-5 gap-y-1.5">
          {FORMATS.map((format) => (
            <Check
              key={format}
              label={t(`transcribe.format.${format}`)}
              checked={settings.formats.includes(format)}
              disabled={settings.formats.length === 1 && settings.formats.includes(format)}
              onChange={(on) => toggleFormat(format, on)}
            />
          ))}
        </div>
      </Field>
      <Field label={t("transcribe.parallel")} help="transcribe.parallel">
        <div className="flex items-center gap-3">
          <input
            type="range"
            className="tx-range min-w-0 flex-1"
            aria-label={t("transcribe.parallel")}
            min={MIN_PARALLEL}
            max={MAX_PARALLEL}
            step={1}
            value={settings.parallel}
            onChange={(event) =>
              patchSettings({ parallel: parallelWithinRange(Number(event.target.value)) })
            }
          />
          <span className="num w-6 text-right text-[length:var(--text-md)] font-medium">
            {settings.parallel}
          </span>
        </div>
        <Forecast />
      </Field>
      <div className="flex flex-wrap items-end gap-4">
        <Switch
          label={t("transcribe.threads.auto")}
          hint={
            plan && automaticThreads
              ? t("transcribe.threads.autoHint", { count: plan.threads_per_job })
              : undefined
          }
          checked={automaticThreads}
          onChange={(auto) =>
            patchSettings({ threads_per_job: auto ? null : (plan?.threads_per_job ?? 4) })
          }
        />
        {!automaticThreads && (
          <NumberField
            className="w-32"
            label={t("transcribe.threads")}
            value={settings.threads_per_job ?? 1}
            min={1}
            max={256}
            onChange={(count) => patchSettings({ threads_per_job: Math.max(1, Math.round(count)) })}
          />
        )}
      </div>
      <PathField
        label={t("transcribe.destination")}
        help="transcribe.destination"
        path={settings.destination}
        placeholder={t("transcribe.destination.desktop")}
        changeLabel={t("common.change")}
        onChange={() => void chooseDestination()}
        resetLabel={settings.destination === null ? undefined : t("transcribe.destination.reset")}
        onReset={() => patchSettings({ destination: null })}
      />
    </Panel>
  );
}
