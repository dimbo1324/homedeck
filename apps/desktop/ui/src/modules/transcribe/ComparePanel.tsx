import { FileAudio, GitCompare, Square } from "lucide-react";
import { useEffect } from "react";

import type { TranscribeCompareResult } from "@/api/types";
import { useLanguage, useT } from "@/i18n/useT";
import { describeCommandError } from "@/lib/commandErrors";
import { describeJobError } from "@/lib/transcribe/codes";
import { formatClock, formatSpeed } from "@/lib/transcribe/format";
import { languageCodes, languageName } from "@/lib/transcribe/languages";
import { modelChoices, modelTitleFor } from "@/lib/transcribe/options";
import { useTranscribeBusy } from "@/store/transcribe/busy";
import {
  cancelCompare,
  chooseRecording,
  forgetModelFor,
  patchCompare,
  startCompare,
  toggleCompareModel,
  preferModelFor,
  useTranscribeCompare,
} from "@/store/transcribe/compare";
import { useTranscribeSetup } from "@/store/transcribe/setup";
import { Badge, Callout, Field, Panel } from "@/ui/layout";

import { Check, LanguageSelect, NumberField } from "./fields";

function baseName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

export function ModelPreferencesPanel() {
  const t = useT();
  const language = useLanguage();
  const status = useTranscribeSetup((state) => state.status);
  const preferences = useTranscribeSetup((state) => state.settings.model_preferences);
  const entries = Object.entries(preferences);
  const effective = Object.entries(status?.effective_models ?? {});
  return (
    <Panel title={t("transcribe.prefs.title")} help="transcribe.prefs">
      {effective.length === 0 ? (
        <p className="text-[length:var(--text-sm)] text-fg-3">{t("transcribe.prefs.none")}</p>
      ) : (
        <ul className="flex flex-col" data-testid="transcribe-prefs">
          {effective.map(([code, id]) => (
            <li key={code} className="tx-row">
              <span className="w-40 shrink-0 font-medium">{languageName(code, language)}</span>
              <span className="min-w-0 flex-1 truncate">{modelTitleFor(status, id)}</span>
              {preferences[code] !== undefined ? (
                <>
                  <Badge tone="accent">{t("transcribe.prefs.chosen")}</Badge>
                  <button
                    type="button"
                    className="btn btn-ghost btn-sm"
                    onClick={() => forgetModelFor(code)}
                  >
                    {t("transcribe.prefs.forget")}
                  </button>
                </>
              ) : (
                <Badge>{t("transcribe.prefs.automatic")}</Badge>
              )}
            </li>
          ))}
          {entries
            .filter(([code]) => !(status?.effective_models[code] !== undefined))
            .map(([code, id]) => (
              <li key={code} className="tx-row">
                <span className="w-40 shrink-0 font-medium">{languageName(code, language)}</span>
                <span className="min-w-0 flex-1 truncate">{modelTitleFor(status, id)}</span>
                <Badge tone="accent">{t("transcribe.prefs.chosen")}</Badge>
                <button
                  type="button"
                  className="btn btn-ghost btn-sm"
                  onClick={() => forgetModelFor(code)}
                >
                  {t("transcribe.prefs.forget")}
                </button>
              </li>
            ))}
        </ul>
      )}
    </Panel>
  );
}

function ResultCard({
  result,
  language: code,
}: {
  result: TranscribeCompareResult;
  language: string;
}) {
  const t = useT();
  const language = useLanguage();
  const preferred = useTranscribeSetup((state) => state.settings.model_preferences[code]);
  return (
    <article className="tx-compare-card" data-testid="transcribe-compare-result">
      <header className="flex flex-wrap items-center gap-2">
        <h4 className="min-w-0 flex-1 truncate font-semibold">{result.model_title}</h4>
        <Badge tone={result.ok ? "success" : "danger"}>
          {result.ok ? t("transcribe.compare.ok") : t("transcribe.compare.failed")}
        </Badge>
      </header>
      <dl className="num grid grid-cols-2 gap-x-3 text-[length:var(--text-xs)] text-fg-3">
        <dt>{t("transcribe.compare.time")}</dt>
        <dd className="text-right text-fg-2">{formatClock(result.elapsed_secs)}</dd>
        <dt>{t("transcribe.compare.speed")}</dt>
        <dd className="text-right text-fg-2">{formatSpeed(result.speed, language)}</dd>
        <dt>{t("transcribe.compare.segments")}</dt>
        <dd className="text-right text-fg-2">{result.segments}</dd>
      </dl>
      {result.ok ? (
        <p className="tx-compare-text selectable">{result.text || t("transcribe.compare.empty")}</p>
      ) : (
        <Callout tone="danger">
          {describeJobError(t, result.error_code, result.error) || t("transcribe.compare.failed")}
        </Callout>
      )}
      {result.ok && (
        <button
          type="button"
          className="btn btn-sm"
          disabled={preferred === result.model_id}
          onClick={() => preferModelFor(code, result.model_id)}
        >
          {preferred === result.model_id
            ? t("transcribe.compare.inUse", { language: languageName(code, language) })
            : t("transcribe.compare.use", { language: languageName(code, language) })}
        </button>
      )}
    </article>
  );
}

export function ComparePanel() {
  const t = useT();
  const status = useTranscribeSetup((state) => state.status);
  const settingsLanguage = useTranscribeSetup((state) => state.settings.language);
  const compare = useTranscribeCompare();
  const busy = useTranscribeBusy();
  const language = compare.language || settingsLanguage;
  const choices = modelChoices(status, language);
  const codes = languageCodes(status);
  const choiceKey = choices.map((model) => model.id).join(",");

  useEffect(() => {
    patchCompare({ models: choiceKey ? choiceKey.split(",") : [] });
  }, [choiceKey]);

  return (
    <Panel title={t("transcribe.compare.title")} help="transcribe.compare">
      <p className="text-[length:var(--text-sm)] text-fg-3">{t("transcribe.compare.intro")}</p>
      <p className="text-[length:var(--text-xs)] text-fg-3">{t("transcribe.compare.filmHint")}</p>
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label={t("transcribe.compare.recording")} className="sm:col-span-2">
          <div className="flex min-w-0 items-center gap-2">
            <FileAudio className="size-3.5 shrink-0 text-fg-3" aria-hidden />
            <span
              className="num selectable min-w-0 flex-1 truncate text-[length:var(--text-xs)]"
              title={compare.input ?? undefined}
            >
              {compare.input ? baseName(compare.input) : t("transcribe.compare.noRecording")}
            </span>
            <button
              type="button"
              className="btn btn-sm"
              disabled={compare.running}
              onClick={() => void chooseRecording()}
            >
              {t("transcribe.compare.choose")}
            </button>
          </div>
        </Field>
        <Field label={t("transcribe.language")}>
          <LanguageSelect
            codes={codes}
            value={language}
            label={t("transcribe.language")}
            disabled={compare.running}
            onChange={(code) => patchCompare({ language: code })}
          />
        </Field>
        <div className="grid grid-cols-2 gap-3">
          <NumberField
            label={t("transcribe.compare.start")}
            value={compare.startSecs}
            min={0}
            disabled={compare.running}
            onChange={(value) => patchCompare({ startSecs: Math.max(0, value) })}
          />
          <NumberField
            label={t("transcribe.compare.length")}
            value={compare.fragmentSecs}
            min={5}
            max={300}
            disabled={compare.running}
            onChange={(value) => patchCompare({ fragmentSecs: Math.max(5, value) })}
          />
        </div>
      </div>
      <Field label={t("transcribe.compare.models")}>
        {choices.length === 0 ? (
          <p className="text-[length:var(--text-sm)] text-fg-3">
            {t("transcribe.compare.noModels")}
          </p>
        ) : (
          <div className="flex flex-wrap gap-x-5 gap-y-1.5">
            {choices.map((model) => (
              <Check
                key={model.id}
                label={model.title}
                checked={compare.models.includes(model.id)}
                disabled={compare.running}
                onChange={() => toggleCompareModel(model.id)}
              />
            ))}
          </div>
        )}
      </Field>
      <div className="flex flex-wrap items-center gap-3">
        <button
          type="button"
          className="btn btn-primary"
          disabled={busy || !compare.input || compare.models.length === 0}
          onClick={() => void startCompare()}
        >
          <GitCompare className="size-3.5" aria-hidden />
          {t("transcribe.compare.run")}
        </button>
        {compare.running && (
          <>
            <button
              type="button"
              className="btn btn-danger btn-sm"
              disabled={compare.cancelling}
              onClick={() => void cancelCompare()}
            >
              <Square className="size-3" aria-hidden />
              {compare.cancelling ? t("transcribe.cancelling") : t("transcribe.cancel")}
            </button>
            {compare.current && (
              <span
                className="num text-[length:var(--text-xs)] text-fg-3"
                data-testid="transcribe-compare-progress"
              >
                {t("transcribe.compare.progress", {
                  index: compare.current.index,
                  total: compare.current.total,
                  model: modelTitleFor(status, compare.current.modelId),
                })}
              </span>
            )}
          </>
        )}
      </div>
      {compare.failure && (
        <Callout tone="danger">
          {describeCommandError(t, compare.failure) || t("transcribe.compare.failed")}
        </Callout>
      )}
      {compare.results.length > 0 && (
        <div className="tx-compare-grid" data-testid="transcribe-compare-results">
          {compare.results.map((result) => (
            <ResultCard
              key={result.model_id}
              result={result}
              language={compare.report?.language ?? language}
            />
          ))}
        </div>
      )}
    </Panel>
  );
}
