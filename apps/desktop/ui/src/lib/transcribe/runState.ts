import type {
  TranscribeEvent,
  TranscribeJobResult,
  TranscribeLogLevel,
  TranscribeOverall,
  TranscribeProcessKind,
  TranscribeResourceSample,
  TranscribeRunPlan,
  TranscribeStage,
} from "@/api/types";

import { clampPercent, memoryPercent } from "./format";

export const LOG_CAP = 2000;
export const HISTORY_CAPACITY = 60;

export interface LogLine {
  id: number;
  at: number;
  level: TranscribeLogLevel;
  job: number | null;
  message: string | null;
  stage: TranscribeStage | null;
}

export interface JobView {
  job: number;
  name: string;
  stage: TranscribeStage;
  /** The furthest step of `PIPELINE` this job has reached; -1 before the first. */
  reached: number;
  percent: number;
  processedSecs: number | null;
  durationSecs: number | null;
  modelTitle: string;
  language: string;
  cpuFallback: boolean;
  pid: number | null;
  process: TranscribeProcessKind | null;
  result: TranscribeJobResult | null;
}

export interface RunView {
  plan: TranscribeRunPlan | null;
  jobs: JobView[];
  overall: TranscribeOverall | null;
  log: LogLine[];
  nextLogId: number;
}

export interface ResourceView {
  latest: TranscribeResourceSample | null;
  cpu: Array<number | null>;
  memory: Array<number | null>;
  gpu: Array<number | null>;
}

export const emptyRunView = (): RunView => ({
  plan: null,
  jobs: [],
  overall: null,
  log: [],
  nextLogId: 1,
});

export const emptyResources = (): ResourceView => ({
  latest: null,
  cpu: [],
  memory: [],
  gpu: [],
});

const FINISHED_STAGE: Record<TranscribeJobResult["status"], TranscribeStage> = {
  done: "done",
  failed: "failed",
  skipped: "skipped",
  cancelled: "cancelled",
};

const TERMINAL_STAGES: ReadonlyArray<TranscribeStage> = ["done", "failed", "skipped", "cancelled"];

export const PIPELINE: ReadonlyArray<TranscribeStage> = [
  "extracting_audio",
  "loading_model",
  "detecting_speech",
  "recognising",
  "separating_speakers",
  "writing_documents",
  "printing_pdf",
];

function pipelineIndex(stage: TranscribeStage): number {
  return stage === "retrying_on_cpu" ? PIPELINE.indexOf("loading_model") : PIPELINE.indexOf(stage);
}

export const isTerminalStage = (stage: TranscribeStage): boolean => TERMINAL_STAGES.includes(stage);

function blankJob(job: number, name: string): JobView {
  return {
    job,
    name,
    stage: "queued",
    reached: -1,
    percent: 0,
    processedSecs: null,
    durationSecs: null,
    modelTitle: "",
    language: "",
    cpuFallback: false,
    pid: null,
    process: null,
    result: null,
  };
}

function jobFromPlan(plan: TranscribeRunPlan["jobs"][number]): JobView {
  return {
    ...blankJob(plan.job, plan.name),
    durationSecs: plan.duration_secs,
    modelTitle: plan.model_title,
    language: plan.language,
  };
}

function appendLog(view: RunView, line: Omit<LogLine, "id">): RunView {
  const log = [...view.log, { ...line, id: view.nextLogId }];
  return {
    ...view,
    log: log.length > LOG_CAP ? log.slice(log.length - LOG_CAP) : log,
    nextLogId: view.nextLogId + 1,
  };
}

function updateJob(view: RunView, job: number, change: (current: JobView) => JobView): RunView {
  const index = view.jobs.findIndex((entry) => entry.job === job);
  const existing = view.jobs[index];
  if (existing) {
    const jobs = view.jobs.slice();
    jobs[index] = change(existing);
    return { ...view, jobs };
  }
  const jobs = [...view.jobs, change(blankJob(job, `#${job}`))].sort((a, b) => a.job - b.job);
  return { ...view, jobs };
}

/** Folds one backend event into the run view; never mutates its argument. */
export function applyRunEvent(view: RunView, event: TranscribeEvent, nowMs: number): RunView {
  switch (event.kind) {
    case "planned":
      return { ...view, plan: event.plan, jobs: event.plan.jobs.map(jobFromPlan) };
    case "stage": {
      const finished = isTerminalStage(event.stage);
      const next = updateJob(view, event.job, (current) => ({
        ...current,
        stage: event.stage,
        reached: Math.max(current.reached, pipelineIndex(event.stage)),
        percent: event.stage === "done" ? 100 : current.percent,
        cpuFallback: current.cpuFallback || event.stage === "retrying_on_cpu",
        pid: event.pid ?? (finished ? null : current.pid),
        process: event.process ?? (finished ? null : current.process),
      }));
      if (event.stage === "queued") return next;
      return appendLog(next, {
        at: nowMs,
        level: event.stage === "failed" ? "error" : "info",
        job: event.job,
        message: null,
        stage: event.stage,
      });
    }
    case "progress":
      return updateJob(view, event.job, (current) => ({
        ...current,
        percent: clampPercent(event.percent),
        processedSecs: event.processed_secs ?? current.processedSecs,
      }));
    case "log":
      return appendLog(view, {
        at: event.at_unix_ms,
        level: event.level,
        job: event.job,
        message: event.message,
        stage: null,
      });
    case "job_finished":
      return updateJob(view, event.result.job, (current) => ({
        ...current,
        stage: FINISHED_STAGE[event.result.status],
        percent: event.result.status === "done" ? 100 : current.percent,
        pid: null,
        process: null,
        result: event.result,
        cpuFallback: current.cpuFallback || event.result.device_used === "cpu",
      }));
    case "overall":
      return { ...view, overall: event.overall };
  }
}

function pushHistory(values: Array<number | null>, value: number | null): Array<number | null> {
  const next = [...values, value];
  return next.length > HISTORY_CAPACITY ? next.slice(next.length - HISTORY_CAPACITY) : next;
}

export function applySample(view: ResourceView, sample: TranscribeResourceSample): ResourceView {
  return {
    latest: sample,
    cpu: pushHistory(view.cpu, sample.cpu_percent),
    memory: pushHistory(
      view.memory,
      memoryPercent(sample.memory_total_bytes, sample.memory_available_bytes),
    ),
    gpu: pushHistory(view.gpu, sample.gpu_percent),
  };
}

export interface OverallFigures {
  total: number;
  done: number;
  failed: number;
  running: number;
  donePercent: number;
  remainingPercent: number;
}

/** What the progress header shows: the backend's own figures once it sent them, otherwise
 * a count from the jobs seen so far. */
export function overallFigures(view: RunView): OverallFigures {
  const overall = view.overall;
  if (overall) {
    const donePercent = clampPercent(overall.done_percent);
    return {
      total: overall.jobs_total,
      done: overall.jobs_done,
      failed: overall.jobs_failed,
      running: overall.jobs_running,
      donePercent,
      remainingPercent: 100 - donePercent,
    };
  }
  const total = view.jobs.length;
  const donePercent =
    total === 0 ? 0 : clampPercent(view.jobs.reduce((sum, job) => sum + job.percent, 0) / total);
  return {
    total,
    done: view.jobs.filter((job) => job.stage === "done").length,
    failed: view.jobs.filter((job) => job.stage === "failed").length,
    running: view.jobs.filter((job) => !isTerminalStage(job.stage) && job.stage !== "queued")
      .length,
    donePercent,
    remainingPercent: 100 - donePercent,
  };
}
