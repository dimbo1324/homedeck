import type {
  TranscribeJobPlan,
  TranscribeJobResult,
  TranscribeOptions,
  TranscribeOutputFile,
  TranscribeReport,
  TranscribeResourceSample,
  TranscribeRunPlan,
  TranscribeStage,
} from "../../types";
import type { MockContext } from "../context";
import { discoverInputs, MOCK_BATCH_FOLDER, transcribeStatus } from "../fixtures";

const RECOGNISE_STEP = 25;
const FIXED_STAGES: ReadonlyArray<TranscribeStage> = [
  "extracting_audio",
  "loading_model",
  "detecting_speech",
];

export function planFor(options: TranscribeOptions): TranscribeRunPlan {
  const status = transcribeStatus();
  const found = discoverInputs(options.inputs).inputs;
  const usable = found.filter((entry) => entry.problem === null);
  const parallel = Math.max(1, options.parallel);
  const batch = options.destination
    ? `${options.destination}\\transcription_2026-12-10_12-00-00`
    : MOCK_BATCH_FOLDER;
  const jobs: TranscribeJobPlan[] = usable.map((entry, index) => {
    const language =
      options.overrides.find((override) => override.path === entry.path)?.language ??
      options.language;
    const modelId = options.model ?? status.effective_models[language] ?? "whisper-large";
    const stem = entry.name.replace(/\.[^.]+$/, "");
    return {
      job: index + 1,
      source: entry.path,
      name: entry.name,
      output_folder: `${batch}\\${stem}`,
      size_bytes: entry.size_bytes,
      duration_secs: entry.duration_secs,
      language,
      track: options.track,
      model_id: modelId,
      model_title: status.models.find((model) => model.id === modelId)?.title ?? modelId,
    };
  });
  const needed = parallel * 2_600_000_000;
  const available = status.available_memory_bytes;
  return {
    batch_folder: jobs.length > 0 ? batch : null,
    jobs,
    rejected: found.filter((entry) => entry.problem !== null),
    forecast: {
      needed_bytes: needed,
      available_bytes: available,
      total_bytes: status.total_memory_bytes,
      fits: available === null || needed <= available,
    },
    threads_per_job: Math.max(1, Math.floor(status.logical_cpus / parallel)),
    warnings: needed > (available ?? Infinity) ? ["low_memory"] : [],
  };
}

interface Lane {
  job: TranscribeJobPlan;
  steps: TranscribeStage[];
  step: number;
  percent: number;
}

function outputsFor(job: TranscribeJobPlan, options: TranscribeOptions): TranscribeOutputFile[] {
  const files: TranscribeOutputFile[] = [];
  const stem = job.name.replace(/\.[^.]+$/, "");
  const extension = { markdown: "md", text: "txt", pdf: "pdf", json: "json" } as const;
  for (const format of options.formats) {
    files.push({ kind: format, path: `${job.output_folder}\\${stem}.${extension[format]}` });
  }
  return files;
}

export function createRunSimulation({ emit, tickMs }: MockContext) {
  let sequence = 0;
  const cancelled = new Set<string>();
  const timers = new Map<string, ReturnType<typeof setInterval>>();

  const start = (options: TranscribeOptions): string => {
    const runId = `transcribe-${++sequence}`;
    const plan = planFor(options);
    const queue = plan.jobs.slice();
    const lanes: Lane[] = [];
    const results: TranscribeJobResult[] = [];
    const startedAt = Date.now();
    const startedUtc = new Date(startedAt).toISOString();
    const send = (event: Record<string, unknown>) =>
      emit("transcribe:event", { run_id: runId, ...event });
    const log = (job: number | null, level: string, message: string) =>
      send({ kind: "log", job, level, at_unix_ms: Date.now(), message });

    const finish = (wasCancelled: boolean) => {
      clearInterval(timers.get(runId));
      timers.delete(runId);
      const report: TranscribeReport = {
        schema_version: 1,
        started_utc: startedUtc,
        finished_utc: new Date(Math.max(Date.now(), startedAt + 1000)).toISOString(),
        batch_folder: plan.batch_folder,
        jobs: results,
        cancelled: wasCancelled,
      };
      emit("transcribe:finished", {
        run_id: runId,
        ok: true,
        cancelled: wasCancelled,
        error: null,
        result: report,
      });
    };

    const complete = (lane: Lane, status: TranscribeJobResult["status"]) => {
      const result: TranscribeJobResult = {
        job: lane.job.job,
        status,
        outputs: status === "done" ? outputsFor(lane.job, options) : [],
        error_code: status === "cancelled" ? "cancelled" : null,
        error: null,
        warnings: lane.job.job === 2 && status === "done" ? ["pdf_no_browser"] : [],
        device_used: options.device === "cpu" ? "cpu" : "auto",
        elapsed_secs: Math.round((Date.now() - startedAt) / 1000) + 12,
        duration_secs: lane.job.duration_secs,
        speakers: 2,
        segments: 40,
      };
      results.push(result);
      send({ kind: "job_finished", result });
    };

    const emitOverall = () => {
      const done = results.filter((result) => result.status === "done").length;
      const failed = results.filter((result) => result.status === "failed").length;
      const total = plan.jobs.length;
      const partial = lanes.reduce((sum, lane) => sum + lane.percent / 100, 0);
      send({
        kind: "overall",
        overall: {
          done_percent: total === 0 ? 100 : ((results.length + partial) / total) * 100,
          elapsed_secs: Math.round((Date.now() - startedAt) / 1000),
          eta_secs: lanes.length > 0 ? 90 : null,
          jobs_total: total,
          jobs_done: done,
          jobs_failed: failed,
          jobs_running: lanes.length,
        },
      });
    };

    const emitResources = () => {
      const sample: TranscribeResourceSample = {
        at_unix_ms: Date.now(),
        cpu_percent: 40 + ((sequence * 7 + results.length * 13 + lanes.length * 17) % 50),
        logical_cpus: 16,
        memory_total_bytes: 32 * 1024 ** 3,
        memory_available_bytes: (14 - lanes.length * 2) * 1024 ** 3,
        gpu_percent: options.device === "cpu" ? null : 55 + ((results.length * 11) % 35),
        gpu_memory_bytes: 3 * 1024 ** 3,
        processes: lanes.map((lane) => ({
          job: lane.job.job,
          pid: 4000 + lane.job.job,
          kind: lane.step === 0 ? "ffmpeg" : "engine",
          cpu_percent: 30 + lane.job.job * 7,
          memory_bytes: 2_400_000_000,
        })),
      };
      emit("transcribe:resources", { run_id: runId, sample });
    };

    const advance = (lane: Lane): boolean => {
      const stage = lane.steps[lane.step];
      if (stage === "recognising" && lane.percent < 100) {
        lane.percent = Math.min(100, lane.percent + RECOGNISE_STEP);
        send({ kind: "progress", job: lane.job.job, percent: lane.percent, processed_secs: null });
        if (lane.percent < 100) return false;
      }
      lane.step += 1;
      const next = lane.steps[lane.step];
      if (!next) return true;
      send({
        kind: "stage",
        job: lane.job.job,
        stage: next,
        pid: 4000 + lane.job.job,
        process:
          next === "printing_pdf" ? "browser" : next === "extracting_audio" ? "ffmpeg" : "engine",
      });
      if (next === "recognising") log(lane.job.job, "info", `${lane.job.name}: 2 speakers found`);
      return false;
    };

    const tick = () => {
      if (cancelled.has(runId)) {
        for (const lane of lanes) complete(lane, "cancelled");
        for (const job of queue) complete({ job, steps: [], step: 0, percent: 0 }, "cancelled");
        emitOverall();
        return finish(true);
      }
      while (lanes.length < Math.max(1, options.parallel) && queue.length > 0) {
        const job = queue.shift() as TranscribeJobPlan;
        const steps: TranscribeStage[] = [
          ...FIXED_STAGES,
          "recognising",
          ...(options.speakers.mode === "off" ? [] : (["separating_speakers"] as const)),
          "writing_documents",
          ...(options.formats.includes("pdf") ? (["printing_pdf"] as const) : []),
        ];
        lanes.push({ job, steps, step: 0, percent: 0 });
        send({
          kind: "stage",
          job: job.job,
          stage: "extracting_audio",
          pid: 4000 + job.job,
          process: "ffmpeg",
        });
        log(job.job, "info", `${job.name}: started`);
      }
      for (const lane of [...lanes]) {
        if (advance(lane)) {
          lanes.splice(lanes.indexOf(lane), 1);
          send({ kind: "stage", job: lane.job.job, stage: "done", pid: null, process: null });
          complete(lane, "done");
        }
      }
      emitOverall();
      emitResources();
      if (lanes.length === 0 && queue.length === 0) finish(false);
    };

    send({ kind: "planned", plan });
    timers.set(runId, setInterval(tick, tickMs));
    return runId;
  };

  return {
    start,
    cancel: (runId: string) => cancelled.add(runId),
  };
}
