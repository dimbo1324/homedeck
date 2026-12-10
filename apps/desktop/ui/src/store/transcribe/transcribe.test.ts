import { waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { MOCK_MEDIA_FILES } from "@/api/mock/fixtures";
import { subscribeBackendEvents } from "@/app/useBackendEvents";
import { callsOf, installMock as install, resetStores } from "@/test/harness";

let stop: (() => void) | null = null;

function installMock(options: Parameters<typeof install>[0] = {}) {
  const mock = install(options);
  stop?.();
  stop = subscribeBackendEvents();
  return mock;
}

import { patchCompare, startCompare, useTranscribeCompare } from "./compare";
import {
  cancelRun,
  receiveTranscribeEvent,
  receiveTranscribeFinished,
  receiveTranscribeResources,
  startRun,
  useTranscribeRun,
} from "./run";
import {
  addPaths,
  currentInputs,
  loadTranscribeSetup,
  patchSettings,
  removeInput,
  setChoice,
  setLanguage,
  setToolsFolder,
  useTranscribeSetup,
} from "./setup";
import {
  applyUpdates,
  receiveTranscribeUpdate,
  runCheck,
  selectedCount,
  toggleFile,
  useTranscribeUpdates,
} from "./updates";

beforeEach(() => resetStores());
afterEach(() => {
  stop?.();
  stop = null;
});

const TIMEOUT = { timeout: 4000 };

async function withFiles(mock = installMock()) {
  await loadTranscribeSetup();
  addPaths(MOCK_MEDIA_FILES);
  await waitFor(() => expect(useTranscribeSetup.getState().plan?.jobs).toHaveLength(3), TIMEOUT);
  return mock;
}

describe("the setup", () => {
  it("loads settings and the tools state once", async () => {
    const mock = installMock();
    await loadTranscribeSetup();
    await loadTranscribeSetup();
    const state = useTranscribeSetup.getState();
    expect(state.loaded).toBe(true);
    expect(state.status?.ready).toBe(true);
    expect(callsOf(mock, "transcribe_load_settings")).toHaveLength(1);
    expect(callsOf(mock, "transcribe_status")).toHaveLength(1);
  });

  it("finds the recordings, plans them, and replans when one is removed or retargeted", async () => {
    const mock = await withFiles();
    expect(currentInputs(useTranscribeSetup.getState())).toEqual(MOCK_MEDIA_FILES);
    expect(useTranscribeSetup.getState().plan?.forecast.fits).toBe(true);

    removeInput(MOCK_MEDIA_FILES[0] as string);
    await waitFor(() => expect(useTranscribeSetup.getState().plan?.jobs).toHaveLength(2), TIMEOUT);

    setChoice(MOCK_MEDIA_FILES[1] as string, { language: "en" });
    await waitFor(() => {
      const jobs = useTranscribeSetup.getState().plan?.jobs ?? [];
      expect(jobs.find((job) => job.name === "lecture.mp4")?.language).toBe("en");
    }, TIMEOUT);
    const last = callsOf(mock, "transcribe_plan").at(-1)?.args.options as {
      overrides: unknown[];
    };
    expect(last.overrides).toEqual([{ path: MOCK_MEDIA_FILES[1], language: "en", track: null }]);
  });

  it("warns through the forecast when the parallel jobs do not fit", async () => {
    await withFiles();
    patchSettings({ parallel: 10 });
    await waitFor(
      () => expect(useTranscribeSetup.getState().plan?.forecast.fits).toBe(false),
      TIMEOUT,
    );
  });

  it("saves the settings after a pause and drops a model the new language cannot use", async () => {
    const mock = installMock();
    await loadTranscribeSetup();
    useTranscribeSetup.setState({ model: "gigaam-ru" });
    setLanguage("en");
    expect(useTranscribeSetup.getState().model).toBeNull();
    await waitFor(() => expect(callsOf(mock, "transcribe_save_settings")).toHaveLength(1), TIMEOUT);
    expect(callsOf(mock, "transcribe_save_settings")[0]?.args.settings).toMatchObject({
      language: "en",
    });
  });

  it("marks inputs that cannot be used and leaves them out of the run", async () => {
    installMock();
    await loadTranscribeSetup();
    addPaths(["C:\\notes\\readme.txt", ...MOCK_MEDIA_FILES.slice(0, 1)]);
    await waitFor(() => expect(useTranscribeSetup.getState().found).toHaveLength(2), TIMEOUT);
    const bad = useTranscribeSetup.getState().found[0];
    expect(bad?.problem).toEqual({ code: "not_media" });
    await waitFor(() => expect(useTranscribeSetup.getState().plan?.jobs).toHaveLength(1), TIMEOUT);
    expect(useTranscribeSetup.getState().plan?.rejected).toHaveLength(1);
  });

  it("reads the tools again when the tools folder changes", async () => {
    const mock = installMock();
    await loadTranscribeSetup();
    await setToolsFolder("D:\\tools");
    expect(useTranscribeSetup.getState().settings.tools_dir).toBe("D:\\tools");
    expect(callsOf(mock, "transcribe_status").at(-1)?.args).toEqual({ toolsDir: "D:\\tools" });
  });
});

describe("a run", () => {
  it("walks three files with two parallel jobs to a report", async () => {
    const mock = await withFiles();
    patchSettings({ parallel: 2 });
    await waitFor(() => expect(useTranscribeSetup.getState().settings.parallel).toBe(2));
    let widest = 0;
    const unsubscribe = useTranscribeRun.subscribe((state) => {
      widest = Math.max(widest, state.view.overall?.jobs_running ?? 0);
    });

    await startRun();
    expect(useTranscribeRun.getState().phase).not.toBe("idle");
    await waitFor(() => expect(useTranscribeRun.getState().phase).toBe("finished"), {
      timeout: 6000,
    });
    unsubscribe();

    const state = useTranscribeRun.getState();
    expect(widest).toBe(2);
    expect(state.failure).toBeNull();
    expect(state.report?.jobs.map((job) => job.status)).toEqual(["done", "done", "done"]);
    expect(state.view.jobs.every((job) => job.stage === "done" && job.percent === 100)).toBe(true);
    expect(state.view.overall?.jobs_done).toBe(3);
    expect(state.view.log.length).toBeGreaterThan(6);
    expect(state.resources.cpu.length).toBeGreaterThan(0);
    expect(state.resources.latest?.processes).toBeDefined();
    const options = callsOf(mock, "start_transcription")[0]?.args.options as {
      parallel: number;
      document_language: string;
    };
    expect(options).toMatchObject({ parallel: 2, document_language: "en" });
  });

  it("cancels, and reports the run as cancelled", async () => {
    await withFiles();
    await startRun();
    await cancelRun();
    expect(useTranscribeRun.getState().cancelling).toBe(true);
    await waitFor(() => expect(useTranscribeRun.getState().phase).toBe("finished"), {
      timeout: 6000,
    });
    expect(useTranscribeRun.getState().report?.cancelled).toBe(true);
    expect(useTranscribeRun.getState().cancelling).toBe(false);
  });

  it("ignores events and samples of any other run, and a second finished event", async () => {
    await withFiles();
    await startRun();
    const own = useTranscribeRun.getState().runId as string;
    receiveTranscribeEvent({
      run_id: "other",
      kind: "log",
      job: null,
      level: "info",
      at_unix_ms: 1,
      message: "stray",
    });
    receiveTranscribeResources({
      run_id: "other",
      sample: {
        at_unix_ms: 1,
        cpu_percent: 1,
        logical_cpus: 1,
        memory_total_bytes: null,
        memory_available_bytes: null,
        gpu_percent: null,
        gpu_memory_bytes: null,
        processes: [],
      },
    });
    expect(useTranscribeRun.getState().view.log.some((line) => line.message === "stray")).toBe(
      false,
    );
    await waitFor(() => expect(useTranscribeRun.getState().phase).toBe("finished"), {
      timeout: 6000,
    });
    const before = useTranscribeRun.getState().report;
    receiveTranscribeFinished({
      run_id: own,
      ok: false,
      cancelled: false,
      error: "late",
      result: null,
    });
    expect(useTranscribeRun.getState().report).toBe(before);
    expect(useTranscribeRun.getState().failure).toBeNull();
  });

  it("shows a failed finish as a failure with no report", async () => {
    installMock({
      overrides: {
        start_transcription: () => {
          setTimeout(
            () =>
              receiveTranscribeFinished({
                run_id: "run-x",
                ok: false,
                cancelled: false,
                error: "no engine",
                error_code: "engine_missing",
                result: null,
              }),
            0,
          );
          return "run-x";
        },
      },
    });
    await loadTranscribeSetup();
    addPaths(MOCK_MEDIA_FILES);
    await waitFor(() => expect(useTranscribeSetup.getState().plan).not.toBeNull(), TIMEOUT);
    await startRun();
    await waitFor(() => expect(useTranscribeRun.getState().phase).toBe("finished"), TIMEOUT);
    expect(useTranscribeRun.getState().report).toBeNull();
    expect(useTranscribeRun.getState().failure).toEqual({
      message: "no engine",
      code: "engine_missing",
    });
  });
});

describe("updates", () => {
  it("checks on demand, pre-selects what can be updated, and applies it with progress", async () => {
    const mock = installMock();
    await loadTranscribeSetup();
    expect(callsOf(mock, "check_transcribe_updates")).toHaveLength(0);

    await runCheck();
    const check = useTranscribeUpdates.getState().check;
    expect(check?.engines.map((engine) => engine.state)).toEqual([
      "update_available",
      "up_to_date",
    ]);
    expect(useTranscribeUpdates.getState()).toMatchObject({
      engines: ["gpu"],
      files: ["gigaam-ru"],
      catalog: true,
    });
    toggleFile("gigaam-ru");
    expect(selectedCount(useTranscribeUpdates.getState())).toBe(2);

    await applyUpdates();
    expect(callsOf(mock, "start_transcribe_update")[0]?.args.selection).toEqual({
      engines: ["gpu"],
      files: [],
      catalog: true,
    });
    await waitFor(() => expect(useTranscribeUpdates.getState().applying).toBe(false), {
      timeout: 6000,
    });
    const state = useTranscribeUpdates.getState();
    expect(state.order).toEqual(["gpu", "catalog"]);
    expect(state.items["gpu"]?.phase).toBe("done");
    expect(state.report?.items.map((item) => [item.item, item.ok])).toEqual([
      ["gpu", true],
      ["catalog", true],
    ]);
  });

  it("reports a failed check without losing the earlier state", async () => {
    installMock({
      overrides: {
        check_transcribe_updates: () => {
          throw { message: "offline", code: "network" };
        },
      },
    });
    await runCheck();
    const state = useTranscribeUpdates.getState();
    expect(state.check).toBeNull();
    expect(state.checkFailure).toEqual({ message: "offline", code: "network" });
    expect(state.checking).toBe(false);
  });

  it("ignores progress that belongs to no update of ours", () => {
    installMock();
    receiveTranscribeUpdate({
      run_id: "stray",
      item: "gpu",
      index: 1,
      total: 1,
      phase: "downloading",
      bytes_done: 1,
      bytes_total: 2,
      error: null,
    });
    expect(useTranscribeUpdates.getState().order).toEqual([]);
  });
});

describe("comparing models", () => {
  it("runs the chosen models and keeps one result per model", async () => {
    const mock = installMock();
    await loadTranscribeSetup();
    patchCompare({ input: MOCK_MEDIA_FILES[0] as string, models: ["whisper-large", "gigaam-ru"] });
    await startCompare();
    await waitFor(() => expect(useTranscribeCompare.getState().running).toBe(false), {
      timeout: 6000,
    });
    const results = useTranscribeCompare.getState().results;
    expect(results.map((result) => result.model_id)).toEqual(["whisper-large", "gigaam-ru"]);
    expect(callsOf(mock, "start_model_comparison")[0]?.args.options).toMatchObject({
      input: MOCK_MEDIA_FILES[0],
      language: "ru",
      fragment_secs: 30,
      models: ["whisper-large", "gigaam-ru"],
    });
  });
});
