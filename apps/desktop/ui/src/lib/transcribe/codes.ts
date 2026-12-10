import type { TranscribeInputProblem } from "@/api/types";
import { isTranslationKey, type Translate } from "@/i18n/translate";

import { describeCommandError } from "@/lib/commandErrors";

import { formatClock } from "./format";

/** The sentence for a stable backend code, or the code itself for one this build does not
 * know: a raw code is still better than a blank. */
export function codeText(t: Translate, prefix: string, code: string): string {
  const key = `${prefix}.${code}`;
  return isTranslationKey(key) ? t(key) : code;
}

/** A job's or comparison's failure: the module's own job codes first, then the shared ones. */
export function describeJobError(
  t: Translate,
  code: string | null,
  message: string | null,
): string {
  const key = code === null ? null : `transcribe.jobError.${code}`;
  if (key !== null && isTranslationKey(key)) return t(key);
  return describeCommandError(t, { code: code ?? undefined, message: message ?? "" });
}

export const stageLabel = (t: Translate, stage: string): string =>
  codeText(t, "transcribe.stage", stage);

export const phaseLabel = (t: Translate, phase: string): string =>
  codeText(t, "transcribe.phase", phase);

export const stateLabel = (t: Translate, state: string): string =>
  codeText(t, "transcribe.itemState", state);

export const layerLabel = (t: Translate, layer: string): string =>
  codeText(t, "transcribe.layer", layer);

export const processLabel = (t: Translate, kind: string): string =>
  codeText(t, "transcribe.process", kind);

export const toolsSourceLabel = (t: Translate, source: string): string =>
  codeText(t, "transcribe.toolsSource", source);

export const modelProblemLabel = (t: Translate, problem: string): string =>
  codeText(t, "transcribe.modelProblem", problem);

/** Warnings are stable codes, possibly followed by `: detail`; only the code is translated. */
export function warningText(t: Translate, warning: string): string {
  const separator = warning.indexOf(":");
  const code = (separator < 0 ? warning : warning.slice(0, separator)).trim();
  const detail = separator < 0 ? "" : warning.slice(separator + 1).trim();
  const key = `transcribe.warning.${code}`;
  if (!isTranslationKey(key)) return warning;
  return detail ? `${t(key)} (${detail})` : t(key);
}

export function problemText(t: Translate, problem: TranscribeInputProblem): string {
  switch (problem.code) {
    case "no_audio":
      return t("transcribe.problem.no_audio", { track: problem.track + 1 });
    case "too_long":
      return t("transcribe.problem.too_long", {
        duration: formatClock(problem.duration_secs),
        max: formatClock(problem.max_secs),
      });
    case "unreadable":
      return t("transcribe.problem.unreadable", { reason: problem.reason });
    default:
      return codeText(t, "transcribe.problem", problem.code);
  }
}
