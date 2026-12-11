import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { MOCK_MEDIA_FILES, transcribeUpdateCheck } from "@/api/mock/fixtures";
import type {
  TranscribeCompareFinishedEvent,
  TranscribeFinishedEvent,
  TranscribeReport,
  TranscribeUpdateFinishedEvent,
} from "@/api/types";
import { DEFAULT_SETTINGS } from "@/lib/transcribe/options";
import { usePreferences } from "@/store/preferences";
import { useToasts } from "@/store/toasts";
import { subscribeBackendEvents } from "@/app/useBackendEvents";
import { callsOf, installMock, resetStores } from "@/test/harness";

import { useTranscribeBusy } from "./busy";
import {
  cancelCompare,
  forgetModelFor,
  patchCompare,
  preferModelFor,
  receiveTranscribeCompare,
  receiveTranscribeCompareFinished,
  startCompare,
  toggleCompareModel,
  useTranscribeCompare,
} from "./compare";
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
  loadTranscribeSetup,
  patchSettings,
  setLanguage,
  setModel,
  useTranscribeSetup,
} from "./setup";
import {
  applyUpdates,
  cancelUpdate,
  defaultSelection,
  receiveTranscribeUpdate,
  receiveTranscribeUpdateFinished,
  rollback,
  runCheck,
  toggleCatalog,
  toggleEngine,
  toggleFile,
  useTranscribeUpdates,
} from "./updates";

let unsubscribe: (() => void) | null = null;

function installWired(options: Parameters<typeof installMock>[0] = {}) {
  const mock = installMock(options);
  unsubscribe?.();
  unsubscribe = subscribeBackendEvents();
  return mock;
}

beforeEach(() => resetStores());
afterEach(() => {
  unsubscribe?.();
  unsubscribe = null;
});

const TIMEOUT = { timeout: 4000 };

const report = (cancelled = false): TranscribeReport => ({
  schema_version: 1,
  started_utc: "2026-12-10T12:00:00Z",
  finished_utc: "2026-12-10T12:01:00Z",
  batch_folder: "C:\\out",
  jobs: [],
  cancelled,
});

const finished = (patch: Partial<TranscribeFinishedEvent> = {}): TranscribeFinishedEvent => ({
  run_id: "run-1",
  ok: true,
  cancelled: false,
  error: null,
  result: report(),
  ...patch,
});

const toastKeys = () => useToasts.getState().items.map((toast) => toast.titleKey);

async function withPlan(overrides: Parameters<typeof installMock>[0] = {}) {
  const mock = installMock(overrides);
  await loadTranscribeSetup();
  addPaths(MOCK_MEDIA_FILES);
  await waitFor(() => expect(useTranscribeSetup.getState().plan).not.toBeNull(), TIMEOUT);
  return mock;
}

describe("the setup defaults", () => {
  it("looks in subfolders, writes beside nothing in particular, runs one job at a time", () => {
    expect(DEFAULT_SETTINGS).toMatchObject({
      recursive: true,
      destination: null,
      parallel: 1,
      language: "ru",
      device: "auto",
    });
    expect(useTranscribeSetup.getState().settings).toEqual(DEFAULT_SETTINGS);
    expect(useTranscribeSetup.getState().settings).not.toBe(DEFAULT_SETTINGS);
  });

  it("keeps a model that still knows the language and forgets it when the tools change", async () => {
    installMock();
    await loadTranscribeSetup();
    setModel("whisper-large");
    setLanguage("fr");
    expect(useTranscribeSetup.getState().model).toBe("whisper-large");
    setModel("gigaam-ru");
    setLanguage("de");
    expect(useTranscribeSetup.getState().model).toBeNull();
  });

  it("sends the interface language as the document language and only the chosen overrides", async () => {
    const mock = await withPlan();
    usePreferences.setState({ language: "ru" });
    patchSettings({ destination: "D:\\out" });
    await waitFor(
      () =>
        expect(
          (callsOf(mock, "transcribe_plan").at(-1)?.args.options as { destination: string })
            .destination,
        ).toBe("D:\\out"),
      TIMEOUT,
    );
    const options = callsOf(mock, "transcribe_plan").at(-1)?.args.options as {
      document_language: string;
      overrides: unknown[];
      recursive: boolean;
    };
    expect(options).toMatchObject({ document_language: "ru", overrides: [], recursive: true });
  });

  it("shows a failed plan as a failed plan, and a failed load as a failed status", async () => {
    installMock({
      overrides: {
        transcribe_plan: () => {
          throw { message: "no", code: "no_inputs" };
        },
        transcribe_status: () => {
          throw { message: "down" };
        },
      },
    });
    await loadTranscribeSetup();
    expect(useTranscribeSetup.getState().statusFailed).toBe(true);
    expect(toastKeys()).toContain("transcribe.statusFailed");
    addPaths(MOCK_MEDIA_FILES);
    await waitFor(() => expect(useTranscribeSetup.getState().planFailed).toBe(true), TIMEOUT);
    expect(useTranscribeSetup.getState().plan).toBeNull();
  });

  it("does not save the settings when saving is rejected without telling the person", async () => {
    installMock({
      overrides: {
        transcribe_save_settings: () => {
          throw { message: "disk full", code: "io" };
        },
      },
    });
    await loadTranscribeSetup();
    patchSettings({ parallel: 2 });
    await waitFor(() => expect(toastKeys()).toContain("transcribe.saveFailed"), TIMEOUT);
    expect(useTranscribeSetup.getState().settings.parallel).toBe(2);
  });
});

describe("starting a run", () => {
  it("releases the busy flag when the command is rejected, and says why", async () => {
    installMock({
      overrides: {
        start_transcription: () => {
          throw { message: "busy", code: "transcribe_busy" };
        },
      },
    });
    const busy = renderHook(() => useTranscribeBusy());
    await loadTranscribeSetup();
    addPaths(MOCK_MEDIA_FILES);
    await waitFor(() => expect(useTranscribeSetup.getState().plan).not.toBeNull(), TIMEOUT);
    await startRun();
    expect(useTranscribeRun.getState().phase).toBe("idle");
    expect(useTranscribeRun.getState().runId).toBeNull();
    expect(busy.result.current).toBe(false);
    const toast = useToasts
      .getState()
      .items.find((item) => item.titleKey === "transcribe.startFailed");
    expect(toast?.tone).toBe("danger");
    expect(toast?.detail).toContain("already running");
    expect(usePreferences.getState().slideByModule["transcribe"]).toBe("files");
  });

  it("is busy while running and free again after each way a run can end", async () => {
    installMock();
    const busy = renderHook(() => useTranscribeBusy());
    expect(busy.result.current).toBe(false);
    await loadTranscribeSetup();
    addPaths(MOCK_MEDIA_FILES);
    await waitFor(() => expect(useTranscribeSetup.getState().plan).not.toBeNull(), TIMEOUT);

    await startRun();
    await waitFor(() => expect(busy.result.current).toBe(true));
    const own = useTranscribeRun.getState().runId as string;
    receiveTranscribeFinished(finished({ run_id: own, ok: false, error: "x", result: null }));
    await waitFor(() => expect(busy.result.current).toBe(false));
    expect(useTranscribeRun.getState().phase).toBe("finished");
  });

  it("replays events and the final event that arrived before the start command returned", async () => {
    const events = installMock({
      overrides: {
        start_transcription: () => {
          receiveTranscribeEvent({
            run_id: "fast",
            kind: "log",
            job: null,
            level: "info",
            at_unix_ms: 5,
            message: "early",
          });
          receiveTranscribeEvent({
            run_id: "other",
            kind: "log",
            job: null,
            level: "info",
            at_unix_ms: 6,
            message: "foreign",
          });
          receiveTranscribeFinished(finished({ run_id: "fast", result: report(true) }));
          return "fast";
        },
      },
    });
    await loadTranscribeSetup();
    addPaths(MOCK_MEDIA_FILES);
    await waitFor(() => expect(useTranscribeSetup.getState().plan).not.toBeNull(), TIMEOUT);
    await startRun();
    const state = useTranscribeRun.getState();
    expect(callsOf(events, "start_transcription")).toHaveLength(1);
    expect(state.phase).toBe("finished");
    expect(state.runId).toBeNull();
    expect(state.report?.cancelled).toBe(true);
    expect(state.view.log.map((line) => line.message)).toEqual(["early"]);
    expect(usePreferences.getState().slideByModule["transcribe"]).toBe("result");
  });

  it("keeps the failure when the final event says ok but carries no report", async () => {
    installMock({
      overrides: {
        start_transcription: () => {
          receiveTranscribeFinished(finished({ run_id: "r", ok: true, error: null, result: null }));
          return "r";
        },
      },
    });
    await loadTranscribeSetup();
    addPaths(MOCK_MEDIA_FILES);
    await waitFor(() => expect(useTranscribeSetup.getState().plan).not.toBeNull(), TIMEOUT);
    await startRun();
    expect(useTranscribeRun.getState()).toMatchObject({
      phase: "finished",
      report: null,
      failure: { message: "" },
    });
  });

  it("drops resource samples of a run that is not ours, accepts ours", async () => {
    installMock();
    await loadTranscribeSetup();
    addPaths(MOCK_MEDIA_FILES);
    await waitFor(() => expect(useTranscribeSetup.getState().plan).not.toBeNull(), TIMEOUT);
    await startRun();
    const own = useTranscribeRun.getState().runId as string;
    const sample = {
      at_unix_ms: 1,
      cpu_percent: 10,
      logical_cpus: 4,
      memory_total_bytes: 100,
      memory_available_bytes: 50,
      gpu_percent: null,
      gpu_memory_bytes: null,
      processes: [],
    };
    const before = useTranscribeRun.getState().resources.cpu.length;
    receiveTranscribeResources({ run_id: "stranger", sample });
    expect(useTranscribeRun.getState().resources.cpu).toHaveLength(before);
    receiveTranscribeResources({ run_id: own, sample });
    expect(useTranscribeRun.getState().resources.cpu).toHaveLength(before + 1);
  });
});

describe("cancelling a run", () => {
  it("does nothing when no run is going", async () => {
    const mock = installMock();
    await cancelRun();
    expect(callsOf(mock, "cancel_transcribe_run")).toHaveLength(0);
    expect(useTranscribeRun.getState().cancelling).toBe(false);
  });

  it("clears the cancelling flag and reports it when the command fails", async () => {
    installMock({
      overrides: {
        cancel_transcribe_run: () => {
          throw { message: "gone" };
        },
      },
    });
    await loadTranscribeSetup();
    addPaths(MOCK_MEDIA_FILES);
    await waitFor(() => expect(useTranscribeSetup.getState().plan).not.toBeNull(), TIMEOUT);
    await startRun();
    await cancelRun();
    expect(useTranscribeRun.getState().cancelling).toBe(false);
    expect(toastKeys()).toContain("transcribe.cancelFailed");
    expect(useTranscribeRun.getState().phase).toBe("running");
  });
});

describe("the update flow", () => {
  it("selects only what can be updated and lets the person toggle each part", () => {
    const check = transcribeUpdateCheck();
    expect(defaultSelection(check)).toEqual({
      engines: ["gpu"],
      files: ["gigaam-ru"],
      catalog: true,
    });
    useTranscribeUpdates.setState({ engines: [], files: [], catalog: false });
    toggleEngine("cpu");
    toggleEngine("gpu");
    toggleEngine("cpu");
    toggleFile("a");
    toggleCatalog();
    expect(useTranscribeUpdates.getState()).toMatchObject({
      engines: ["gpu"],
      files: ["a"],
      catalog: true,
    });
  });

  it("refuses to apply with no check, with nothing selected, and twice at once", async () => {
    const mock = installMock();
    await applyUpdates();
    expect(callsOf(mock, "start_transcribe_update")).toHaveLength(0);
    await runCheck();
    useTranscribeUpdates.setState({ engines: [], files: [], catalog: false });
    await applyUpdates();
    expect(callsOf(mock, "start_transcribe_update")).toHaveLength(0);
    useTranscribeUpdates.setState({ catalog: true, applying: true });
    await applyUpdates();
    expect(callsOf(mock, "start_transcribe_update")).toHaveLength(0);
  });

  it("does not start a second check while one runs, and clears an old failure on the next", async () => {
    let calls = 0;
    const mock = installMock({
      overrides: {
        check_transcribe_updates: () => {
          calls += 1;
          if (calls === 1) throw { message: "offline", code: "network" };
          return transcribeUpdateCheck();
        },
      },
    });
    await runCheck();
    expect(useTranscribeUpdates.getState().checkFailure?.code).toBe("network");
    useTranscribeUpdates.setState({ checking: true });
    await runCheck();
    expect(callsOf(mock, "check_transcribe_updates")).toHaveLength(1);
    useTranscribeUpdates.setState({ checking: false });
    await runCheck();
    expect(useTranscribeUpdates.getState()).toMatchObject({ checkFailure: null, checking: false });
    expect(useTranscribeUpdates.getState().check).not.toBeNull();
  });

  it("frees the module when the backend refuses to start an update because it is busy", async () => {
    installMock({
      overrides: {
        start_transcribe_update: () => {
          throw { message: "busy", code: "transcribe_busy" };
        },
      },
    });
    const busy = renderHook(() => useTranscribeBusy());
    await runCheck();
    await applyUpdates();
    expect(useTranscribeUpdates.getState().applying).toBe(false);
    expect(busy.result.current).toBe(false);
    const toast = useToasts
      .getState()
      .items.find((item) => item.titleKey === "transcribe.update.startFailed");
    expect(toast?.detail).toContain("already running");
  });

  it("follows progress per item in order, then a failed finish keeps the report and toasts", async () => {
    const mock = installMock({
      overrides: {
        start_transcribe_update: () => {
          receiveTranscribeUpdate({
            run_id: "u1",
            item: "gpu",
            index: 1,
            total: 2,
            phase: "downloading",
            bytes_done: 10,
            bytes_total: 100,
            error: null,
          });
          return "u1";
        },
      },
    });
    const busy = renderHook(() => useTranscribeBusy());
    await runCheck();
    await applyUpdates();
    expect(useTranscribeUpdates.getState().applying).toBe(true);
    expect(busy.result.current).toBe(true);
    expect(useTranscribeUpdates.getState().order).toEqual(["gpu"]);

    receiveTranscribeUpdate({
      run_id: "u1",
      item: "gpu",
      index: 1,
      total: 2,
      phase: "verifying",
      bytes_done: 100,
      bytes_total: 100,
      error: null,
    });
    receiveTranscribeUpdate({
      run_id: "u1",
      item: "catalog",
      index: 2,
      total: 2,
      phase: "downloading",
      bytes_done: 1,
      bytes_total: null,
      error: null,
    });
    receiveTranscribeUpdate({
      run_id: "other",
      item: "zzz",
      index: 1,
      total: 1,
      phase: "failed",
      bytes_done: 0,
      bytes_total: null,
      error: "stray",
    });
    const state = useTranscribeUpdates.getState();
    expect(state.order).toEqual(["gpu", "catalog"]);
    expect(state.items["gpu"]?.phase).toBe("verifying");
    expect(state.items["zzz"]).toBeUndefined();

    const done: TranscribeUpdateFinishedEvent = {
      run_id: "u1",
      ok: false,
      error: "The download does not match",
      error_code: "checksum_mismatch",
      result: {
        cancelled: false,
        items: [
          { item: "gpu", ok: false, installed: null, error_code: "checksum_mismatch", error: "x" },
        ],
      },
    };
    receiveTranscribeUpdateFinished(done);
    receiveTranscribeUpdateFinished(done);
    const after = useTranscribeUpdates.getState();
    expect(after).toMatchObject({
      applying: false,
      cancelling: false,
      failure: { code: "checksum_mismatch" },
      check: null,
    });
    expect(after.report?.items).toHaveLength(1);
    expect(toastKeys().filter((key) => key === "transcribe.update.failed")).toHaveLength(1);
    await waitFor(() => expect(busy.result.current).toBe(false));
    await waitFor(() => expect(callsOf(mock, "transcribe_status").length).toBeGreaterThan(0));
  });

  it("an ok finish clears the failure, the check and refreshes the tools", async () => {
    const mock = installWired();
    await loadTranscribeSetup();
    await runCheck();
    await applyUpdates();
    await waitFor(() => expect(useTranscribeUpdates.getState().applying).toBe(false), {
      timeout: 6000,
    });
    expect(useTranscribeUpdates.getState()).toMatchObject({ failure: null, check: null });
    expect(callsOf(mock, "transcribe_status").length).toBeGreaterThanOrEqual(2);
    expect(toastKeys()).not.toContain("transcribe.update.failed");
  });

  it("cancels an update by its run id and reports a failed cancel", async () => {
    const mock = installMock({
      overrides: {
        start_transcribe_update: () => "u2",
        cancel_transcribe_run: () => {
          throw { message: "gone" };
        },
      },
    });
    await cancelUpdate();
    expect(callsOf(mock, "cancel_transcribe_run")).toHaveLength(0);
    await runCheck();
    await applyUpdates();
    await cancelUpdate();
    expect(callsOf(mock, "cancel_transcribe_run")[0]?.args).toEqual({ runId: "u2" });
    expect(useTranscribeUpdates.getState().cancelling).toBe(false);
    expect(toastKeys()).toContain("transcribe.cancelFailed");
  });
});

describe("rolling a component back", () => {
  it("shows the older engine again and says so", async () => {
    const mock = installMock();
    await loadTranscribeSetup();
    expect(useTranscribeSetup.getState().status?.engines[0]?.previous_version).toBe("0.4.1");
    await rollback({ kind: "engine", build: "gpu" });
    expect(useTranscribeUpdates.getState().rollingBack).toBeNull();
    expect(useTranscribeSetup.getState().status?.engines[0]?.previous_version).toBeNull();
    expect(toastKeys()).toContain("transcribe.rollback.done");
    expect(callsOf(mock, "rollback_transcribe_component")[0]?.args.target).toEqual({
      kind: "engine",
      build: "gpu",
    });
  });

  it("keeps the old status and reports the reason when there is nothing to roll back", async () => {
    installMock({
      overrides: {
        rollback_transcribe_component: () => {
          throw { message: "none", code: "nothing_to_roll_back" };
        },
      },
    });
    await loadTranscribeSetup();
    const before = useTranscribeSetup.getState().status;
    await rollback({ kind: "file", id: "whisper-large" });
    expect(useTranscribeSetup.getState().status).toBe(before);
    expect(useTranscribeUpdates.getState().rollingBack).toBeNull();
    const toast = useToasts
      .getState()
      .items.find((item) => item.titleKey === "transcribe.rollback.failed");
    expect(toast?.detail).toBe("There is no previous version to return to.");
  });

  it("marks which component is being rolled back while the command runs", async () => {
    let seen: string | null = null;
    installMock({
      overrides: {
        rollback_transcribe_component: () => {
          seen = useTranscribeUpdates.getState().rollingBack;
          throw { message: "x" };
        },
      },
    });
    await rollback({ kind: "engine", build: "cpu" });
    expect(seen).toBe("engine:cpu");
    await rollback({ kind: "file", id: "m1" });
    expect(seen).toBe("file:m1");
  });
});

describe("the comparison flow", () => {
  it("does nothing without a recording or without a model, and not while running", async () => {
    const mock = installMock();
    await startCompare();
    patchCompare({ input: "C:\\a.mp3" });
    await startCompare();
    patchCompare({ models: ["whisper-large"], running: true });
    await startCompare();
    expect(callsOf(mock, "start_model_comparison")).toHaveLength(0);
  });

  it("toggles models, falls back to the setup language, and sends the setup's device, tools, speech detection and clean-up", async () => {
    const mock = installMock();
    await loadTranscribeSetup();
    patchSettings({
      language: "en",
      device: "cpu",
      tools_dir: "D:\\t",
      speech_detection: "sensitive",
      clean_audio: true,
    });
    patchCompare({ input: "C:\\a.mp3", startSecs: 12, fragmentSecs: 20 });
    toggleCompareModel("whisper-large");
    toggleCompareModel("gigaam-ru");
    toggleCompareModel("gigaam-ru");
    await startCompare();
    expect(callsOf(mock, "start_model_comparison")[0]?.args.options).toEqual({
      input: "C:\\a.mp3",
      language: "en",
      start_secs: 12,
      fragment_secs: 20,
      models: ["whisper-large"],
      device: "cpu",
      track: 0,
      speech_detection: "sensitive",
      clean_audio: true,
      tools_dir: "D:\\t",
    });
    patchCompare({ running: false });
  });

  it("frees the module and tells the person when the comparison cannot start", async () => {
    installMock({
      overrides: {
        start_model_comparison: () => {
          throw { message: "busy", code: "transcribe_busy" };
        },
      },
    });
    const busy = renderHook(() => useTranscribeBusy());
    patchCompare({ input: "C:\\a.mp3", models: ["whisper-large"] });
    await startCompare();
    expect(useTranscribeCompare.getState().running).toBe(false);
    expect(busy.result.current).toBe(false);
    expect(toastKeys()).toContain("transcribe.compare.startFailed");
  });

  it("replaces a model's result, ignores other runs and takes the report on finish", async () => {
    installMock({ overrides: { start_model_comparison: () => "c1" } });
    patchCompare({ input: "C:\\a.mp3", models: ["a", "b"] });
    await startCompare();
    expect(useTranscribeCompare.getState().running).toBe(true);
    const result = (model: string, text: string) => ({
      model_id: model,
      model_title: model,
      ok: true,
      elapsed_secs: 1,
      speed: 1,
      text,
      segments: 1,
      error_code: null,
      error: null,
    });
    receiveTranscribeCompare({ run_id: "c1", kind: "started", index: 1, total: 2, model_id: "a" });
    expect(useTranscribeCompare.getState().current).toEqual({ index: 1, total: 2, modelId: "a" });
    receiveTranscribeCompare({
      run_id: "c1",
      kind: "finished",
      index: 1,
      total: 2,
      result: result("a", "one"),
    });
    receiveTranscribeCompare({
      run_id: "c1",
      kind: "finished",
      index: 1,
      total: 2,
      result: result("a", "two"),
    });
    receiveTranscribeCompare({
      run_id: "zz",
      kind: "finished",
      index: 1,
      total: 2,
      result: result("z", "no"),
    });
    expect(useTranscribeCompare.getState().results.map((entry) => entry.text)).toEqual(["two"]);

    const final: TranscribeCompareFinishedEvent = {
      run_id: "c1",
      ok: true,
      error: null,
      result: {
        input: "C:\\a.mp3",
        language: "ru",
        start_secs: 0,
        fragment_secs: 30,
        results: [result("a", "two"), result("b", "three")],
        cancelled: false,
      },
    };
    receiveTranscribeCompareFinished(final);
    receiveTranscribeCompareFinished({ ...final, ok: false, error: "late", result: null });
    expect(useTranscribeCompare.getState()).toMatchObject({
      running: false,
      current: null,
      failure: null,
    });
    expect(useTranscribeCompare.getState().results).toHaveLength(2);
  });

  it("keeps what had been compared when the run ends in failure", async () => {
    installMock({ overrides: { start_model_comparison: () => "c2" } });
    patchCompare({ input: "C:\\a.mp3", models: ["a"] });
    await startCompare();
    receiveTranscribeCompare({
      run_id: "c2",
      kind: "finished",
      index: 1,
      total: 1,
      result: {
        model_id: "a",
        model_title: "A",
        ok: false,
        elapsed_secs: 1,
        speed: null,
        text: "",
        segments: 0,
        error_code: "engine_failed",
        error: "boom",
      },
    });
    receiveTranscribeCompareFinished({
      run_id: "c2",
      ok: false,
      error: "no engine",
      error_code: "engine_missing",
      result: null,
    });
    const state = useTranscribeCompare.getState();
    expect(state.running).toBe(false);
    expect(state.failure).toEqual({ message: "no engine", code: "engine_missing" });
    expect(state.results).toHaveLength(1);
  });

  it("cancels by run id and clears the flag when that fails", async () => {
    const mock = installMock({
      overrides: {
        start_model_comparison: () => "c3",
        cancel_transcribe_run: () => {
          throw { message: "gone" };
        },
      },
    });
    await cancelCompare();
    expect(callsOf(mock, "cancel_transcribe_run")).toHaveLength(0);
    patchCompare({ input: "C:\\a.mp3", models: ["a"] });
    await startCompare();
    await cancelCompare();
    expect(callsOf(mock, "cancel_transcribe_run")[0]?.args).toEqual({ runId: "c3" });
    expect(useTranscribeCompare.getState().cancelling).toBe(false);
  });

  it("records and forgets the preferred model per language in the settings", async () => {
    const mock = installMock();
    await loadTranscribeSetup();
    preferModelFor("ru", "gigaam-ru");
    preferModelFor("en", "whisper-large");
    forgetModelFor("ru");
    expect(useTranscribeSetup.getState().settings.model_preferences).toEqual({
      en: "whisper-large",
    });
    await waitFor(() => expect(callsOf(mock, "transcribe_save_settings")).toHaveLength(1), TIMEOUT);
    expect(callsOf(mock, "transcribe_save_settings")[0]?.args.settings).toMatchObject({
      model_preferences: { en: "whisper-large" },
    });
  });
});

describe("one backend job at a time", () => {
  it("is busy whichever of the three kinds is going", async () => {
    const busy = renderHook(() => useTranscribeBusy());
    expect(busy.result.current).toBe(false);
    act(() => useTranscribeCompare.setState({ running: true }));
    expect(busy.result.current).toBe(true);
    act(() => useTranscribeCompare.setState({ running: false }));
    expect(busy.result.current).toBe(false);
    act(() => useTranscribeUpdates.setState({ applying: true }));
    expect(busy.result.current).toBe(true);
    act(() => useTranscribeUpdates.setState({ applying: false }));
    act(() => useTranscribeRun.setState({ phase: "running" }));
    expect(busy.result.current).toBe(true);
  });
});
