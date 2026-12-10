import { describe, expect, it } from "vitest";

import type {
  TranscribeEvent,
  TranscribeJobResult,
  TranscribeRunPlan,
  TranscribeStage,
} from "@/api/types";

import {
  applyRunEvent,
  applySample,
  emptyResources,
  emptyRunView,
  isTerminalStage,
  overallFigures,
  PIPELINE,
  type RunView,
} from "./runState";

const plan: TranscribeRunPlan = {
  batch_folder: "C:\\out",
  jobs: [1, 2, 3].map((job) => ({
    job,
    source: `C:\\in\\${job}.mp3`,
    name: `${job}.mp3`,
    output_folder: `C:\\out\\${job}`,
    size_bytes: 1,
    duration_secs: 60 * job,
    language: "ru",
    track: 0,
    model_id: "m",
    model_title: "Model",
  })),
  rejected: [],
  forecast: { needed_bytes: 1, available_bytes: 2, total_bytes: 4, fits: true },
  threads_per_job: 2,
  warnings: [],
};

const result = (job: number, patch: Partial<TranscribeJobResult> = {}): TranscribeJobResult => ({
  job,
  status: "done",
  outputs: [],
  error_code: null,
  error: null,
  warnings: [],
  device_used: "auto",
  elapsed_secs: 3,
  duration_secs: 60,
  speakers: null,
  segments: null,
  ...patch,
});

const stage = (job: number, name: TranscribeStage, pid: number | null = null): TranscribeEvent => ({
  kind: "stage",
  job,
  stage: name,
  pid,
  process: pid === null ? null : "engine",
});

const run = (events: TranscribeEvent[], from: RunView = emptyRunView()) =>
  events.reduce((view, event, index) => applyRunEvent(view, event, 100 + index), from);

const jobOf = (view: RunView, job: number) => view.jobs.find((entry) => entry.job === job);

describe("stages of a job", () => {
  it("never moves the furthest reached step back, even when events arrive out of order", () => {
    const view = run([
      { kind: "planned", plan },
      stage(1, "recognising"),
      stage(1, "loading_model"),
      stage(1, "extracting_audio"),
    ]);
    expect(jobOf(view, 1)?.reached).toBe(PIPELINE.indexOf("recognising"));
    expect(jobOf(view, 1)?.stage).toBe("extracting_audio");
  });

  it("counts a retry on the processor as the model loading again, and remembers it", () => {
    const view = run([
      { kind: "planned", plan },
      stage(2, "recognising"),
      stage(2, "retrying_on_cpu"),
      stage(2, "loading_model"),
      stage(2, "recognising"),
    ]);
    expect(jobOf(view, 2)).toMatchObject({ cpuFallback: true, reached: 3, stage: "recognising" });
  });

  it("does not put a waiting job in the log, but logs every other step once", () => {
    const view = run([
      { kind: "planned", plan },
      stage(1, "queued"),
      stage(1, "extracting_audio"),
      stage(1, "failed"),
    ]);
    expect(view.log.map((line) => [line.stage, line.level])).toEqual([
      ["extracting_audio", "info"],
      ["failed", "error"],
    ]);
    expect(view.log.map((line) => line.id)).toEqual([1, 2]);
    expect(view.nextLogId).toBe(3);
  });

  it("keeps the process id until a step names another or the job ends", () => {
    let view = run([{ kind: "planned", plan }, stage(1, "extracting_audio", 11)]);
    view = run([stage(1, "loading_model")], view);
    expect(jobOf(view, 1)).toMatchObject({ pid: 11, process: "engine" });
    view = run([stage(1, "recognising", 12)], view);
    expect(jobOf(view, 1)?.pid).toBe(12);
    view = run([stage(1, "done")], view);
    expect(jobOf(view, 1)).toMatchObject({ pid: null, process: null, percent: 100 });
  });

  it("tells terminal steps from running ones", () => {
    for (const name of ["done", "failed", "skipped", "cancelled"] as const) {
      expect(isTerminalStage(name)).toBe(true);
    }
    for (const name of ["queued", "recognising", "retrying_on_cpu", "printing_pdf"] as const) {
      expect(isTerminalStage(name)).toBe(false);
    }
  });
});

describe("progress", () => {
  it("clamps to 0..100, keeps the last processed seconds when none are given", () => {
    const view = run([
      { kind: "planned", plan },
      { kind: "progress", job: 1, percent: 30, processed_secs: 18 },
      { kind: "progress", job: 1, percent: -4, processed_secs: null },
    ]);
    expect(jobOf(view, 1)).toMatchObject({ percent: 0, processedSecs: 18 });
    const high = run([{ kind: "progress", job: 1, percent: 101, processed_secs: 5 }], view);
    expect(jobOf(high, 1)?.percent).toBe(100);
  });

  it("treats a number that is not a number as no progress", () => {
    const view = run([{ kind: "progress", job: 1, percent: Number.NaN, processed_secs: null }]);
    expect(jobOf(view, 1)?.percent).toBe(0);
  });

  it("keeps jobs it was told about in order of their number", () => {
    const view = run([
      { kind: "progress", job: 9, percent: 1, processed_secs: null },
      { kind: "progress", job: 4, percent: 2, processed_secs: null },
      { kind: "progress", job: 6, percent: 3, processed_secs: null },
    ]);
    expect(view.jobs.map((job) => job.job)).toEqual([4, 6, 9]);
    expect(view.jobs.map((job) => job.name)).toEqual(["#4", "#6", "#9"]);
  });
});

describe("finishing a job", () => {
  it.each([
    ["done", "done", 100],
    ["failed", "failed", 0],
    ["skipped", "skipped", 0],
    ["cancelled", "cancelled", 0],
  ] as const)("a %s job ends on the %s step with %i percent", (status, expected, percent) => {
    const view = run([
      { kind: "planned", plan },
      { kind: "job_finished", result: result(1, { status }) },
    ]);
    expect(jobOf(view, 1)).toMatchObject({ stage: expected, percent, pid: null, process: null });
  });

  it("keeps the percent a failed job had reached", () => {
    const view = run([
      { kind: "planned", plan },
      { kind: "progress", job: 1, percent: 42, processed_secs: 25 },
      {
        kind: "job_finished",
        result: result(1, { status: "failed", error_code: "engine_failed" }),
      },
    ]);
    expect(jobOf(view, 1)).toMatchObject({ percent: 42, stage: "failed" });
    expect(jobOf(view, 1)?.result?.error_code).toBe("engine_failed");
  });

  it("a second finish for the same job replaces the result and adds no job", () => {
    const first = result(1, { elapsed_secs: 1 });
    const second = result(1, { elapsed_secs: 2 });
    const view = run([
      { kind: "planned", plan },
      { kind: "job_finished", result: first },
      { kind: "job_finished", result: second },
    ]);
    expect(view.jobs).toHaveLength(3);
    expect(jobOf(view, 1)?.result).toBe(second);
    expect(jobOf(view, 1)?.stage).toBe("done");
  });

  it("creates a job that finishes before anything was said about it", () => {
    const view = run([{ kind: "job_finished", result: result(5, { status: "skipped" }) }]);
    expect(view.jobs).toHaveLength(1);
    expect(jobOf(view, 5)).toMatchObject({ name: "#5", stage: "skipped" });
  });

  it("marks a job that ran on the processor from its result alone", () => {
    const view = run([
      { kind: "planned", plan },
      { kind: "job_finished", result: result(2, { device_used: "cpu" }) },
    ]);
    expect(jobOf(view, 2)?.cpuFallback).toBe(true);
    expect(jobOf(view, 1)?.cpuFallback).toBe(false);
  });
});

describe("the plan and the log", () => {
  it("seeds waiting jobs from the plan with their length, model and language", () => {
    const view = run([{ kind: "planned", plan }]);
    expect(view.jobs.map((job) => job.stage)).toEqual(["queued", "queued", "queued"]);
    expect(view.jobs.map((job) => job.durationSecs)).toEqual([60, 120, 180]);
    expect(view.jobs[0]).toMatchObject({ modelTitle: "Model", language: "ru", reached: -1 });
    expect(view.plan).toBe(plan);
  });

  it("starts the jobs over when the plan arrives again", () => {
    const view = run([
      { kind: "planned", plan },
      stage(1, "recognising"),
      { kind: "planned", plan: { ...plan, jobs: plan.jobs.slice(0, 1) } },
    ]);
    expect(view.jobs).toHaveLength(1);
    expect(jobOf(view, 1)?.stage).toBe("queued");
    expect(view.log).toHaveLength(1);
  });

  it("takes a log line's own time and level and ties it to a job or to none", () => {
    const view = run([
      { kind: "log", job: 2, level: "warning", at_unix_ms: 777, message: "slow" },
      { kind: "log", job: null, level: "error", at_unix_ms: 778, message: "all" },
    ]);
    expect(view.log).toEqual([
      { id: 1, at: 777, level: "warning", job: 2, message: "slow", stage: null },
      { id: 2, at: 778, level: "error", job: null, message: "all", stage: null },
    ]);
    expect(view.jobs).toEqual([]);
  });

  it("stamps a stage line with the moment it was received", () => {
    const view = applyRunEvent(emptyRunView(), stage(1, "recognising"), 4242);
    expect(view.log[0]?.at).toBe(4242);
  });

  it("never changes the view it was given", () => {
    const before = run([{ kind: "planned", plan }, stage(1, "recognising", 3)]);
    const snapshot = structuredClone(before);
    run(
      [
        { kind: "progress", job: 1, percent: 50, processed_secs: 3 },
        { kind: "job_finished", result: result(1) },
        { kind: "log", job: null, level: "info", at_unix_ms: 1, message: "x" },
      ],
      before,
    );
    expect(before).toEqual(snapshot);
  });
});

describe("overall figures", () => {
  it("counts running jobs as those that began and have not ended", () => {
    const view = run([
      { kind: "planned", plan },
      stage(1, "recognising"),
      stage(2, "queued"),
      { kind: "job_finished", result: result(3, { status: "failed" }) },
    ]);
    expect(overallFigures(view)).toMatchObject({ total: 3, running: 1, done: 0, failed: 1 });
  });

  it("is zero for an empty run, and averages the percent of every job", () => {
    expect(overallFigures(emptyRunView())).toMatchObject({
      total: 0,
      donePercent: 0,
      remainingPercent: 100,
    });
    const view = run([
      { kind: "planned", plan },
      { kind: "progress", job: 1, percent: 100, processed_secs: null },
      { kind: "progress", job: 2, percent: 50, processed_secs: null },
    ]);
    expect(overallFigures(view).donePercent).toBe(50);
  });

  it("prefers the backend's figures and clamps a percent out of range", () => {
    const view = run([
      { kind: "planned", plan },
      {
        kind: "overall",
        overall: {
          done_percent: 130,
          elapsed_secs: 4,
          eta_secs: null,
          jobs_total: 3,
          jobs_done: 3,
          jobs_failed: 0,
          jobs_running: 0,
        },
      },
    ]);
    expect(view.overall?.eta_secs).toBeNull();
    expect(overallFigures(view)).toMatchObject({ donePercent: 100, remainingPercent: 0, done: 3 });
  });

  it("follows the newest overall event for the estimate of the time left", () => {
    const overall = (eta: number | null) =>
      ({
        kind: "overall",
        overall: {
          done_percent: 10,
          elapsed_secs: 10,
          eta_secs: eta,
          jobs_total: 2,
          jobs_done: 0,
          jobs_failed: 0,
          jobs_running: 1,
        },
      }) satisfies TranscribeEvent;
    const view = run([overall(90), overall(60), overall(null)]);
    expect(view.overall?.eta_secs).toBeNull();
  });
});

describe("resource samples", () => {
  const sample = (patch: Partial<Parameters<typeof applySample>[1]> = {}) => ({
    at_unix_ms: 1,
    cpu_percent: 10,
    logical_cpus: 8,
    memory_total_bytes: 1000,
    memory_available_bytes: 250,
    gpu_percent: 30,
    gpu_memory_bytes: 5,
    processes: [],
    ...patch,
  });

  it("keeps a gap for a metric the machine could not read", () => {
    const view = applySample(
      applySample(emptyResources(), sample()),
      sample({ cpu_percent: null, memory_total_bytes: null, gpu_percent: null }),
    );
    expect(view.cpu).toEqual([10, null]);
    expect(view.memory).toEqual([75, null]);
    expect(view.gpu).toEqual([30, null]);
    expect(view.latest?.cpu_percent).toBeNull();
  });

  it("does not change the history it was given", () => {
    const base = applySample(emptyResources(), sample());
    applySample(base, sample());
    expect(base.cpu).toHaveLength(1);
  });
});
