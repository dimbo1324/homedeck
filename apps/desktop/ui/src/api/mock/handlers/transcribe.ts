import type {
  TranscribeApplyReport,
  TranscribeCompareOptions,
  TranscribeCompareResult,
  TranscribeModelEntry,
  TranscribeOptions,
  TranscribeRollbackTarget,
  TranscribeSettings,
  TranscribeToolsStatus,
  TranscribeUpdateCheck,
  TranscribeUpdateSelection,
} from "../../types";
import type { MockContext, MockHandlers } from "../context";
import {
  discoverInputs,
  localModelStatus,
  transcribeSettings,
  transcribeStatus,
  transcribeUpdateCheck,
} from "../fixtures";
import { createRunSimulation, planFor } from "./transcribeRun";

const CHUNKS = 4;

export function transcribeHandlers(context: MockContext): MockHandlers {
  const { emit, tickMs } = context;
  const simulation = createRunSimulation(context);
  let sequence = 0;
  let settings: TranscribeSettings = transcribeSettings();
  let status: TranscribeToolsStatus = transcribeStatus();
  const cancelled = new Set<string>();

  const compare = (options: TranscribeCompareOptions): string => {
    const runId = `compare-${++sequence}`;
    const results: TranscribeCompareResult[] = [];
    let index = 0;
    const step = () => {
      if (cancelled.has(runId)) return done(true);
      const id = options.models[index];
      if (!id) return done(false);
      const title = status.models.find((model) => model.id === id)?.title ?? id;
      emit("transcribe:compare", {
        run_id: runId,
        kind: "started",
        index: index + 1,
        total: options.models.length,
        model_id: id,
      });
      const result: TranscribeCompareResult = {
        model_id: id,
        model_title: title,
        ok: true,
        elapsed_secs: 6 + index * 4,
        speed: 5 - index * 1.5,
        text: `${title}: a short fragment of ${options.fragment_secs} seconds.`,
        segments: 3,
        error_code: null,
        error: null,
      };
      results.push(result);
      index += 1;
      setTimeout(() => {
        emit("transcribe:compare", {
          run_id: runId,
          kind: "finished",
          index,
          total: options.models.length,
          result,
        });
        setTimeout(step, tickMs);
      }, tickMs);
    };
    const done = (wasCancelled: boolean) =>
      emit("transcribe:compare-finished", {
        run_id: runId,
        ok: true,
        error: null,
        result: {
          input: options.input,
          language: options.language,
          start_secs: options.start_secs,
          fragment_secs: options.fragment_secs,
          results,
          cancelled: wasCancelled,
        },
      });
    setTimeout(step, tickMs);
    return runId;
  };

  const update = (check: TranscribeUpdateCheck, selection: TranscribeUpdateSelection): string => {
    const runId = `update-${++sequence}`;
    const items = [
      ...selection.engines,
      ...selection.files,
      ...(selection.catalog ? ["catalog"] : []),
    ];
    const report: TranscribeApplyReport = { items: [], cancelled: false };
    const phases = ["downloading", "verifying", "installing", "done"] as const;
    let itemIndex = 0;
    let phaseIndex = 0;
    let chunk = 0;
    const total = 48_000_000;
    const timer = setInterval(() => {
      const item = items[itemIndex];
      if (cancelled.has(runId) || !item) {
        clearInterval(timer);
        report.cancelled = cancelled.has(runId);
        emit("transcribe:update-finished", {
          run_id: runId,
          ok: true,
          error: null,
          result: report,
        });
        return;
      }
      const phase = phases[phaseIndex] ?? "done";
      const done = phase === "downloading" ? Math.round((++chunk / CHUNKS) * total) : total;
      emit("transcribe:update", {
        run_id: runId,
        item,
        index: itemIndex + 1,
        total: items.length,
        phase,
        bytes_done: done,
        bytes_total: total,
        error: null,
      });
      if (phase === "downloading" && chunk < CHUNKS) return;
      phaseIndex += 1;
      if (phase === "done") {
        report.items.push({
          item,
          ok: true,
          installed: check.catalog.latest_sha256,
          error_code: null,
          error: null,
        });
        itemIndex += 1;
        phaseIndex = 0;
        chunk = 0;
      }
    }, tickMs);
    return runId;
  };

  return {
    transcribe_load_settings: () => settings,
    transcribe_save_settings: ({ settings: next }) => {
      settings = next as TranscribeSettings;
    },
    transcribe_status: () => status,
    transcribe_discover: ({ inputs }) => discoverInputs(inputs as string[]),
    transcribe_plan: ({ options }) => planFor(options as TranscribeOptions),
    start_transcription: ({ options }) => simulation.start(options as TranscribeOptions),
    cancel_transcribe_run: ({ runId }) => {
      cancelled.add(runId as string);
      simulation.cancel(runId as string);
    },
    start_model_comparison: ({ options }) => compare(options as TranscribeCompareOptions),
    check_transcribe_updates: () => transcribeUpdateCheck(),
    start_transcribe_update: ({ check, selection }) =>
      update(check as TranscribeUpdateCheck, selection as TranscribeUpdateSelection),
    rollback_transcribe_component: ({ target }) => {
      const wanted = target as TranscribeRollbackTarget;
      status = {
        ...status,
        engines: status.engines.map((engine) =>
          wanted.kind === "engine" && engine.build === wanted.build
            ? { ...engine, version: engine.previous_version, previous_version: null }
            : engine,
        ),
        models: status.models.map((model) =>
          wanted.kind === "file" && model.id === wanted.id
            ? { ...model, has_previous: false }
            : model,
        ),
      };
      return status;
    },
    add_local_transcribe_model: ({ entry }) => {
      status = {
        ...status,
        models: [...status.models, localModelStatus(entry as TranscribeModelEntry)],
      };
      return status;
    },
    remove_local_transcribe_model: ({ id }) => {
      status = { ...status, models: status.models.filter((model) => model.id !== id) };
      return status;
    },
  };
}
