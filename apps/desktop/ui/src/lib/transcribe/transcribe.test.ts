import { describe, expect, it } from "vitest";

import type { TranscribeEvent, TranscribeJobResult, TranscribeRunPlan } from "@/api/types";
import { translate } from "@/i18n/translate";

import { describeJobError, problemText, warningText } from "./codes";
import {
  elapsedBetween,
  formatClock,
  formatIsoUtc,
  formatLogTime,
  formatOptionalClock,
  memoryPercent,
  shortSha,
} from "./format";
import { isLanguageCode, languageCodes, PRIMARY_LANGUAGES } from "./languages";
import { draftToEntry, emptyModelDraft, type ModelDraft, validateModelDraft } from "./modelEntry";
import { buildOptions, DEFAULT_SETTINGS, modelChoices, parallelWithinRange } from "./options";
import {
  applyRunEvent,
  applySample,
  emptyResources,
  emptyRunView,
  HISTORY_CAPACITY,
  LOG_CAP,
  overallFigures,
} from "./runState";
import { transcribeStatus } from "@/api/mock/fixtures";

const en = (key: Parameters<typeof translate>[1], params?: Record<string, string | number>) =>
  translate("en", key, params);
const ru = (key: Parameters<typeof translate>[1], params?: Record<string, string | number>) =>
  translate("ru", key, params);

const plan: TranscribeRunPlan = {
  batch_folder: "C:\\out\\batch",
  jobs: [1, 2].map((job) => ({
    job,
    source: `C:\\in\\${job}.mp3`,
    name: `${job}.mp3`,
    output_folder: `C:\\out\\batch\\${job}`,
    size_bytes: 1,
    duration_secs: 60,
    language: "ru",
    track: 0,
    model_id: "m",
    model_title: "Model",
  })),
  rejected: [],
  forecast: { needed_bytes: 1, available_bytes: 2, total_bytes: 4, fits: true },
  threads_per_job: 4,
  warnings: [],
};

const apply = (events: TranscribeEvent[]) =>
  events.reduce((view, event, index) => applyRunEvent(view, event, 1000 + index), emptyRunView());

describe("durations and moments", () => {
  it("writes hh:mm:ss with hours always present", () => {
    expect(formatClock(0)).toBe("00:00:00");
    expect(formatClock(59.9)).toBe("00:00:59");
    expect(formatClock(3725)).toBe("01:02:05");
    expect(formatClock(100 * 3600)).toBe("100:00:00");
    expect(formatClock(-5)).toBe("00:00:00");
    expect(formatOptionalClock(null)).toBe("–");
  });

  it("states the zone and the seconds", () => {
    expect(formatLogTime(Date.UTC(2026, 11, 10, 9, 5, 7))).toBe("09:05:07");
    expect(formatIsoUtc("2026-12-10T12:00:03Z")).toBe("2026-12-10 12:00:03 UTC");
    expect(formatIsoUtc("not a date")).toBe("not a date");
    expect(elapsedBetween("2026-12-10T12:00:00Z", "2026-12-10T12:01:30Z")).toBe(90);
    expect(elapsedBetween("x", "y")).toBeNull();
    expect(shortSha("abcdef0123456789")).toBe("abcdef01");
    expect(shortSha(null)).toBe("–");
  });

  it("measures memory use from total and available", () => {
    expect(memoryPercent(100, 25)).toBe(75);
    expect(memoryPercent(null, 25)).toBeNull();
    expect(memoryPercent(0, 0)).toBeNull();
  });
});

describe("languages", () => {
  it("lists the five main ones first, then what the installed models add", () => {
    const status = transcribeStatus();
    status.models[2] = { ...status.models[2]!, languages: ["en", "fr", "ja"] };
    expect(languageCodes(status)).toEqual([...PRIMARY_LANGUAGES, "fr", "ja"]);
    expect(languageCodes(null)).toEqual([...PRIMARY_LANGUAGES]);
  });

  it("accepts exactly two lowercase letters", () => {
    expect(isLanguageCode("ru")).toBe(true);
    for (const bad of ["", "r", "rus", "RU", "r1"]) expect(isLanguageCode(bad)).toBe(false);
  });
});

describe("the run view", () => {
  it("seeds every job from the plan and follows stage and progress", () => {
    const view = apply([
      { kind: "planned", plan },
      { kind: "stage", job: 1, stage: "recognising", pid: 10, process: "engine" },
      { kind: "progress", job: 1, percent: 40, processed_secs: 24 },
    ]);
    expect(view.jobs.map((job) => job.stage)).toEqual(["recognising", "queued"]);
    expect(view.jobs[0]).toMatchObject({ percent: 40, pid: 10, process: "engine", reached: 3 });
    expect(view.log).toHaveLength(1);
    expect(view.log[0]).toMatchObject({ stage: "recognising", job: 1 });
  });

  it("marks a CPU retry and a finished job", () => {
    const result: TranscribeJobResult = {
      job: 1,
      status: "done",
      outputs: [],
      error_code: null,
      error: null,
      warnings: [],
      device_used: "cpu",
      elapsed_secs: 5,
      duration_secs: 60,
      speakers: 2,
      segments: 3,
    };
    const view = apply([
      { kind: "planned", plan },
      { kind: "stage", job: 1, stage: "retrying_on_cpu", pid: null, process: null },
      { kind: "job_finished", result },
    ]);
    expect(view.jobs[0]).toMatchObject({ stage: "done", percent: 100, cpuFallback: true });
    expect(view.jobs[0]?.result).toBe(result);
  });

  it("clamps progress and creates a job it was not told about", () => {
    const view = apply([{ kind: "progress", job: 7, percent: 250, processed_secs: null }]);
    expect(view.jobs[0]).toMatchObject({ job: 7, percent: 100 });
  });

  it("caps the log at its limit, keeping the newest lines", () => {
    let view = emptyRunView();
    for (let index = 0; index < LOG_CAP + 25; index += 1) {
      view = applyRunEvent(
        view,
        { kind: "log", job: null, level: "info", at_unix_ms: index, message: `line ${index}` },
        0,
      );
    }
    expect(view.log).toHaveLength(LOG_CAP);
    expect(view.log[0]?.message).toBe("line 25");
    expect(view.log.at(-1)?.message).toBe(`line ${LOG_CAP + 24}`);
  });

  it("takes overall figures from the backend, else counts the jobs", () => {
    const counted = apply([
      { kind: "planned", plan },
      { kind: "progress", job: 1, percent: 50, processed_secs: null },
    ]);
    expect(overallFigures(counted)).toMatchObject({ total: 2, donePercent: 25, running: 0 });
    const reported = applyRunEvent(
      counted,
      {
        kind: "overall",
        overall: {
          done_percent: 60,
          elapsed_secs: 9,
          eta_secs: 30,
          jobs_total: 2,
          jobs_done: 1,
          jobs_failed: 0,
          jobs_running: 1,
        },
      },
      0,
    );
    expect(overallFigures(reported)).toMatchObject({
      done: 1,
      running: 1,
      donePercent: 60,
      remainingPercent: 40,
    });
  });
});

describe("resource history", () => {
  it("keeps the last samples and a gap where the GPU is absent", () => {
    let view = emptyResources();
    for (let index = 0; index < HISTORY_CAPACITY + 5; index += 1) {
      view = applySample(view, {
        at_unix_ms: index,
        cpu_percent: index,
        logical_cpus: 8,
        memory_total_bytes: 100,
        memory_available_bytes: 40,
        gpu_percent: null,
        gpu_memory_bytes: null,
        processes: [],
      });
    }
    expect(view.cpu).toHaveLength(HISTORY_CAPACITY);
    expect(view.cpu.at(-1)).toBe(HISTORY_CAPACITY + 4);
    expect(view.memory.at(-1)).toBe(60);
    expect(view.gpu.every((value) => value === null)).toBe(true);
  });
});

describe("a model entered by hand", () => {
  const valid: ModelDraft = {
    ...emptyModelDraft(),
    id: "my-model.v1",
    title: "My model",
    backend: "whisper",
    engineBackend: "whisper",
    repo: "owner/name",
    file: "model.gguf",
    approxRamMb: "900",
    license: "MIT",
  };

  it("accepts a complete entry and writes the optional parts only when given", () => {
    expect(validateModelDraft(valid)).toEqual([]);
    expect(draftToEntry(valid)).toEqual({
      id: "my-model.v1",
      title: "My model",
      backend: "whisper",
      engine_backend: "whisper",
      source: { repo: "owner/name", file: "model.gguf" },
      hotwords: false,
      approx_ram_mb: 900,
      license: "MIT",
    });
    const full = draftToEntry({
      ...valid,
      sha256: "A".repeat(64),
      languages: "ru, en",
      revision: "main",
      hotwords: true,
    });
    expect(full).toMatchObject({ sha256: "a".repeat(64), languages: ["ru", "en"], hotwords: true });
    expect(full.source.revision).toBe("main");
  });

  it("refuses each field the Rust catalog would refuse", () => {
    const refused = (patch: Partial<ModelDraft>) => validateModelDraft({ ...valid, ...patch });
    expect(refused({ id: "Upper" })).toContain("id");
    expect(refused({ id: "-start" })).toContain("id");
    expect(refused({ id: "a".repeat(65) })).toContain("id");
    expect(refused({ repo: "no-slash" })).toContain("repo");
    expect(refused({ file: "model.txt" })).toContain("file");
    expect(refused({ file: "dir/model.gguf" })).toContain("file");
    expect(refused({ file: "dir\\model.bin" })).toContain("file");
    expect(refused({ file: ".gguf" })).toContain("file");
    expect(refused({ sha256: "abc" })).toContain("sha256");
    expect(refused({ languages: "rus" })).toContain("languages");
    expect(refused({ approxRamMb: "0" })).toContain("approxRamMb");
    expect(refused({ title: " " })).toContain("title");
    expect(refused({ file: "model.bin", sha256: "f".repeat(64) })).toEqual([]);
  });
});

describe("building the run options", () => {
  const input = {
    settings: { ...DEFAULT_SETTINGS, language: "en", parallel: 2 },
    inputs: ["C:\\a.mp3", "C:\\b.mp3"],
    track: 1,
    model: null,
    hotwordsFile: null,
    choices: {
      "C:\\a.mp3": { language: "de", track: null },
      "C:\\b.mp3": { language: null, track: null },
      "C:\\gone.mp3": { language: "fr", track: null },
    },
    documentLanguage: "ru" as const,
  };

  it("sends the remembered speech detection and clean-up with the run", () => {
    const options = buildOptions({
      ...input,
      settings: { ...input.settings, speech_detection: "strict", clean_audio: true },
    });
    expect(options.speech_detection).toBe("strict");
    expect(options.clean_audio).toBe(true);
    expect(buildOptions(input)).toMatchObject({ speech_detection: "standard", clean_audio: false });
  });

  it("carries settings across and keeps overrides only for inputs that remain", () => {
    const options = buildOptions(input);
    expect(options).toMatchObject({
      inputs: input.inputs,
      language: "en",
      parallel: 2,
      track: 1,
      document_language: "ru",
      destination: null,
      model: null,
    });
    expect(options.overrides).toEqual([{ path: "C:\\a.mp3", language: "de", track: null }]);
  });

  it("offers only installed, usable models that know the language", () => {
    const status = transcribeStatus();
    expect(modelChoices(status, "ru").map((model) => model.id)).toEqual([
      "whisper-large",
      "gigaam-ru",
    ]);
    expect(modelChoices(status, "fr").map((model) => model.id)).toEqual(["whisper-large"]);
    status.models[0] = { ...status.models[0]!, compatible: false };
    expect(modelChoices(status, "fr")).toEqual([]);
  });

  it("keeps the parallel count within 1 to 10", () => {
    expect([0, 1, 4.6, 10, 11, Number.NaN].map(parallelWithinRange)).toEqual([1, 1, 5, 10, 10, 1]);
  });
});

describe("codes in words", () => {
  it("translates warnings and keeps a detail after the colon", () => {
    expect(warningText(en, "low_memory")).toBe("Memory is low; the run may be slow.");
    expect(warningText(en, "pdf_failed: timeout")).toBe("The PDF could not be made. (timeout)");
    expect(warningText(en, "something_new")).toBe("something_new");
    expect(warningText(ru, "hotwords_ignored")).not.toMatch(/[A-Za-z]/);
  });

  it("explains an input problem with its numbers", () => {
    expect(problemText(en, { code: "too_long", duration_secs: 7200, max_secs: 3600 })).toBe(
      "Too long: 02:00:00, limit 01:00:00",
    );
    expect(problemText(en, { code: "no_audio", track: 0 })).toBe("No audio on track 1");
    expect(problemText(ru, { code: "not_media" })).toBe("Не аудио и не видео");
  });

  it("prefers the module's job codes, then the shared ones, then the backend's text", () => {
    expect(describeJobError(en, "engine_failed", "boom")).toBe(
      "The recognition engine stopped with an error.",
    );
    expect(describeJobError(en, "cancelled", null)).toBe("The operation was cancelled.");
    expect(describeJobError(en, "brand_new", "backend words")).toBe("backend words");
  });
});
