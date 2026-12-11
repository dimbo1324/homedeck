import type {
  TranscribeDiscoveredInput,
  TranscribeFileOverride,
  TranscribeModelStatus,
  TranscribeOptions,
  TranscribeRunPlan,
  TranscribeSettings,
  TranscribeToolsStatus,
} from "@/api/types";

export const MIN_PARALLEL = 1;
export const MAX_PARALLEL = 10;
export const DEFAULT_SETTINGS: TranscribeSettings = {
  schema_version: 1,
  tools_dir: null,
  language: "ru",
  model_preferences: {},
  speakers: { mode: "auto", max: 6 },
  speech_detection: "standard",
  clean_audio: false,
  device: "auto",
  formats: ["markdown", "text", "pdf", "json"],
  recursive: true,
  parallel: 1,
  threads_per_job: null,
  destination: null,
};

export interface FileChoice {
  language: string | null;
  track: number | null;
}

export interface OptionsInput {
  settings: TranscribeSettings;
  inputs: string[];
  track: number;
  model: string | null;
  hotwordsFile: string | null;
  choices: Record<string, FileChoice>;
  documentLanguage: "en" | "ru";
}

export function buildOptions(input: OptionsInput): TranscribeOptions {
  const { settings } = input;
  const overrides: TranscribeFileOverride[] = input.inputs.flatMap((path) => {
    const choice = input.choices[path];
    if (!choice || (choice.language === null && choice.track === null)) return [];
    return [{ path, language: choice.language, track: choice.track }];
  });
  return {
    inputs: input.inputs,
    recursive: settings.recursive,
    language: settings.language,
    overrides,
    model: input.model,
    speakers: settings.speakers,
    track: input.track,
    hotwords_file: input.hotwordsFile,
    speech_detection: settings.speech_detection,
    clean_audio: settings.clean_audio,
    device: settings.device,
    formats: settings.formats,
    document_language: input.documentLanguage,
    destination: settings.destination,
    parallel: settings.parallel,
    threads_per_job: settings.threads_per_job,
    tools_dir: settings.tools_dir,
  };
}

export function modelCoversLanguage(model: TranscribeModelStatus, language: string): boolean {
  return model.languages === null || model.languages.includes(language);
}

/** Installed, usable models that can recognise the language. */
export function modelChoices(
  status: TranscribeToolsStatus | null,
  language: string,
): TranscribeModelStatus[] {
  return (status?.models ?? []).filter(
    (model) => model.present && model.compatible && modelCoversLanguage(model, language),
  );
}

export function modelTitleFor(status: TranscribeToolsStatus | null, id: string | null): string {
  if (id === null) return "";
  return status?.models.find((model) => model.id === id)?.title ?? id;
}

export function isPlannable(plan: TranscribeRunPlan | null): boolean {
  return plan !== null && plan.jobs.length > 0;
}

/** The inputs a run would take: everything found that the person has not removed. */
export function runnableInputs(
  found: ReadonlyArray<TranscribeDiscoveredInput>,
  removed: ReadonlySet<string>,
): string[] {
  return found.filter((entry) => !removed.has(entry.path)).map((entry) => entry.path);
}

export function parallelWithinRange(value: number): number {
  if (!Number.isFinite(value)) return MIN_PARALLEL;
  return Math.min(MAX_PARALLEL, Math.max(MIN_PARALLEL, Math.round(value)));
}
