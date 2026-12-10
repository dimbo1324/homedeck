import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import { transcribeStatus, transcribeUpdateCheck } from "@/api/mock/fixtures";
import type {
  TranscribeCompareResult,
  TranscribeJobResult,
  TranscribeReport,
  TranscribeResourceSample,
} from "@/api/types";
import { subscribeBackendEvents } from "@/app/useBackendEvents";
import { usePreferences } from "@/store/preferences";
import { useToasts } from "@/store/toasts";
import { useTranscribeCompare } from "@/store/transcribe/compare";
import { useTranscribeRun } from "@/store/transcribe/run";
import { useTranscribeSetup } from "@/store/transcribe/setup";
import { useTranscribeUpdates } from "@/store/transcribe/updates";
import { callsOf, installMock, resetStores } from "@/test/harness";

import { AddModelPanel } from "./AddModelPanel";
import { ComparePanel, ModelPreferencesPanel } from "./ComparePanel";
import { LogPanel } from "./LogPanel";
import { OverallPanel } from "./OverallPanel";
import { ResourcesPanel } from "./ResourcesPanel";
import { ResultSlide } from "./ResultSlide";
import { UpdatesPanel } from "./UpdatesPanel";

beforeEach(() => resetStores());

const TIMEOUT = { timeout: 4000 };

function readyStatus() {
  useTranscribeSetup.setState({ status: transcribeStatus(), loaded: true });
}

const toasts = () => useToasts.getState().items;

describe("UpdatesPanel", () => {
  it("offers the check, says the network is used only on a press, and shows nothing else yet", () => {
    installMock();
    render(<UpdatesPanel />);
    expect(screen.getByRole("button", { name: "Check for updates" })).toBeEnabled();
    expect(screen.getByText(/only part of this module that uses the network/)).toBeInTheDocument();
    expect(screen.queryByTestId("transcribe-update-rows")).toBeNull();
    expect(screen.queryByRole("button", { name: /Update selected/ })).toBeNull();
  });

  it("is switched off while the module is busy and while a check runs", () => {
    installMock();
    render(<UpdatesPanel />);
    act(() => useTranscribeRun.setState({ phase: "running" }));
    expect(screen.getByRole("button", { name: "Check for updates" })).toBeDisabled();
    act(() => useTranscribeRun.setState({ phase: "idle" }));
    expect(screen.getByRole("button", { name: "Check for updates" })).toBeEnabled();
    act(() => useTranscribeUpdates.setState({ checking: true }));
    expect(screen.getByRole("button", { name: "Checking…" })).toBeDisabled();
  });

  it("says in words why a check failed, whatever the code", async () => {
    installMock({
      overrides: {
        check_transcribe_updates: () => {
          throw { message: "offline", code: "network" };
        },
      },
    });
    render(<UpdatesPanel />);
    await userEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    expect(await screen.findByText(/The network request failed/)).toBeInTheDocument();

    act(() =>
      useTranscribeUpdates.setState({ checkFailure: { message: "weird", code: "never_heard" } }),
    );
    expect(screen.getByText("weird")).toBeInTheDocument();
    act(() => useTranscribeUpdates.setState({ checkFailure: { message: "" } }));
    expect(screen.getByText("The check failed.")).toBeInTheDocument();
  });

  it.each([
    ["host_not_allowed", "The update source is not on the list of allowed sites."],
    ["http_status", "The server answered with an error."],
    ["bad_metadata", "The server's answer could not be understood."],
    ["checksum_mismatch", "The downloaded file does not match its checksum and was discarded."],
    ["no_checksum", "The source gives no checksum, so the download cannot be verified."],
    ["no_asset", "The release has no build for this system."],
    ["smoke_test_failed", "The new engine failed its test run and was not installed."],
    ["transcribe_busy", "A transcription, comparison or update is already running"],
  ])("explains the %s error of a check", (code, sentence) => {
    installMock();
    render(<UpdatesPanel />);
    act(() => useTranscribeUpdates.setState({ checkFailure: { message: "raw", code } }));
    expect(
      screen.getByText(new RegExp(sentence.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"))),
    ).toBeInTheDocument();
    expect(screen.queryByText("raw")).toBeNull();
  });

  it("explains each code in Russian too", () => {
    installMock();
    usePreferences.setState({ language: "ru" });
    render(<UpdatesPanel />);
    act(() => useTranscribeUpdates.setState({ checkFailure: { message: "raw", code: "network" } }));
    expect(screen.queryByText("raw")).toBeNull();
    expect(screen.getByRole("button", { name: "Проверить обновления" })).toBeInTheDocument();
    expect(document.body.textContent).toMatch(/Не удалось|сеть|сет/i);
  });

  it("lists rows, disables what cannot be updated and counts the selection", async () => {
    installMock();
    render(<UpdatesPanel />);
    act(() => {
      const check = transcribeUpdateCheck();
      useTranscribeUpdates.setState({
        check,
        engines: ["gpu"],
        files: ["gigaam-ru"],
        catalog: true,
      });
    });
    const rows = screen.getByTestId("transcribe-update-rows");
    expect(within(rows).getByRole("checkbox", { name: "Engine: Processor build" })).toBeDisabled();
    expect(
      within(rows).getByRole("checkbox", { name: "Engine: Graphics card build" }),
    ).toBeEnabled();
    const apply = screen.getByRole("button", { name: "Update selected (3)" });
    expect(apply).toBeEnabled();
    await userEvent.click(within(rows).getByRole("checkbox", { name: "Model catalog" }));
    expect(screen.getByRole("button", { name: "Update selected (2)" })).toBeEnabled();
    act(() => useTranscribeUpdates.setState({ engines: [], files: [], catalog: false }));
    expect(screen.getByRole("button", { name: "Update selected (0)" })).toBeDisabled();
  });

  it("shows sources that could not be read, and says when nothing is new", () => {
    installMock();
    render(<UpdatesPanel />);
    act(() =>
      useTranscribeUpdates.setState({
        check: { ...transcribeUpdateCheck(), news: [], news_errors: ["huggingface.co: timed out"] },
      }),
    );
    expect(screen.getByText("Nothing new was found.")).toBeInTheDocument();
    expect(screen.getByTestId("transcribe-news-errors")).toHaveTextContent("timed out");
  });

  it("shows a row's own error next to it", () => {
    installMock();
    render(<UpdatesPanel />);
    const check = transcribeUpdateCheck();
    const [gpu] = check.engines;
    if (!gpu) throw new Error("fixture has no engine");
    gpu.error = "release list unreadable";
    act(() => useTranscribeUpdates.setState({ check }));
    expect(screen.getByText("release list unreadable")).toBeInTheDocument();
  });

  it("shows progress per item, and a cancel button only while updating", async () => {
    installMock();
    readyStatus();
    render(<UpdatesPanel />);
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
    act(() =>
      useTranscribeUpdates.setState({
        applying: true,
        order: ["gpu", "gigaam-ru"],
        items: {
          gpu: {
            item: "gpu",
            index: 1,
            total: 2,
            phase: "downloading",
            bytes_done: 50,
            bytes_total: 100,
            error: null,
          },
          "gigaam-ru": {
            item: "gigaam-ru",
            index: 2,
            total: 2,
            phase: "verifying",
            bytes_done: 0,
            bytes_total: null,
            error: null,
          },
        },
      }),
    );
    const progress = screen.getByTestId("transcribe-update-progress");
    expect(progress).toHaveTextContent("Engine: Graphics card build");
    expect(progress).toHaveTextContent("(1/2)");
    expect(progress).toHaveTextContent("Downloading");
    expect(progress).toHaveTextContent("GigaAM Russian");
    expect(within(progress).getAllByRole("progressbar")).toHaveLength(2);
    expect(screen.getByRole("button", { name: "Cancel" })).toBeEnabled();
    act(() => useTranscribeUpdates.setState({ cancelling: true }));
    expect(screen.getByRole("button", { name: "Cancelling…" })).toBeDisabled();
  });

  it("explains a failed update and each failed item in words", () => {
    installMock();
    readyStatus();
    render(<UpdatesPanel />);
    act(() =>
      useTranscribeUpdates.setState({
        failure: { message: "raw", code: "checksum_mismatch" },
        report: {
          cancelled: true,
          items: [
            { item: "gpu", ok: true, installed: "a".repeat(64), error_code: null, error: null },
            { item: "gigaam-ru", ok: false, installed: null, error_code: "no_asset", error: "x" },
          ],
        },
      }),
    );
    expect(screen.getByText(/does not match its checksum/)).toBeInTheDocument();
    act(() =>
      useTranscribeUpdates.setState({
        failure: null,
      }),
    );
    const result = screen.getByTestId("transcribe-update-result");
    expect(result).toHaveTextContent("The update was cancelled.");
    expect(result).toHaveTextContent("The release has no build for this system.");
    expect(result).toHaveTextContent("aaaaaaaa");
    expect(within(result).getAllByText("Done").length).toBeGreaterThan(0);
    expect(within(result).getAllByText("Failed")).toHaveLength(1);
  });

  it("falls back to its own sentence when a failed update has no words at all", () => {
    installMock();
    render(<UpdatesPanel />);
    act(() => useTranscribeUpdates.setState({ failure: { message: "" } }));
    expect(screen.getByText("The update did not finish.")).toBeInTheDocument();
  });
});

describe("ComparePanel", () => {
  it("cannot start without a recording and offers only models that know the language", async () => {
    installMock();
    readyStatus();
    render(<ComparePanel />);
    await waitFor(() => expect(screen.getAllByRole("checkbox")).toHaveLength(2));
    expect(screen.getByRole("button", { name: "Compare" })).toBeDisabled();
    expect(screen.getByText("Nothing chosen")).toBeInTheDocument();
    await userEvent.selectOptions(
      screen.getByRole("combobox", { name: "Recording language" }),
      "en",
    );
    await waitFor(() =>
      expect(screen.queryByRole("checkbox", { name: "GigaAM Russian" })).toBeNull(),
    );
    expect(screen.getByRole("checkbox", { name: "Whisper Large" })).toBeChecked();
  });

  it("says so when no installed model covers the language", async () => {
    installMock();
    readyStatus();
    useTranscribeCompare.setState({ language: "ja" });
    const status = transcribeStatus();
    status.models = status.models.map((model) => ({ ...model, languages: ["ru"] }));
    useTranscribeSetup.setState({ status });
    render(<ComparePanel />);
    expect(screen.getByText("No installed model covers this language.")).toBeInTheDocument();
    expect(screen.queryAllByRole("checkbox")).toHaveLength(0);
  });

  it("takes the chosen recording and starts only with a model selected", async () => {
    const mock = installMock({
      pickOpenFiles: () => ["C:\\Recordings\\interview.mp3"],
    });
    const stop = subscribeBackendEvents();
    readyStatus();
    render(<ComparePanel />);
    await waitFor(() => expect(screen.getAllByRole("checkbox")).toHaveLength(2));
    await userEvent.click(screen.getByRole("button", { name: "Choose…" }));
    expect(await screen.findByText("interview.mp3")).toBeInTheDocument();
    for (const box of screen.getAllByRole("checkbox")) await userEvent.click(box);
    expect(screen.getByRole("button", { name: "Compare" })).toBeDisabled();
    await userEvent.click(screen.getByRole("checkbox", { name: "GigaAM Russian" }));
    expect(screen.getByRole("button", { name: "Compare" })).toBeEnabled();
    await userEvent.click(screen.getByRole("button", { name: "Compare" }));
    await waitFor(() => expect(callsOf(mock, "start_model_comparison")).toHaveLength(1));
    expect(callsOf(mock, "start_model_comparison")[0]?.args.options).toMatchObject({
      input: "C:\\Recordings\\interview.mp3",
      models: ["gigaam-ru"],
    });
    await waitFor(() => expect(useTranscribeCompare.getState().running).toBe(false), {
      timeout: 6000,
    });
    stop();
  });

  it("keeps the whole form still while a comparison runs and shows where it is", () => {
    installMock();
    readyStatus();
    render(<ComparePanel />);
    act(() =>
      useTranscribeCompare.setState({
        input: "C:\\a.mp3",
        running: true,
        current: { index: 2, total: 3, modelId: "gigaam-ru" },
      }),
    );
    expect(screen.getByRole("button", { name: "Choose…" })).toBeDisabled();
    expect(screen.getByTestId("transcribe-compare-progress")).toHaveTextContent(
      "2 of 3: GigaAM Russian",
    );
    expect(screen.getByRole("button", { name: "Cancel" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Compare" })).toBeDisabled();
    act(() => useTranscribeCompare.setState({ cancelling: true }));
    expect(screen.getByRole("button", { name: "Cancelling…" })).toBeDisabled();
  });

  it("shows a model that failed as a sentence with no way to choose it", () => {
    installMock();
    readyStatus();
    render(<ComparePanel />);
    const failed: TranscribeCompareResult = {
      model_id: "whisper-large",
      model_title: "Whisper Large",
      ok: false,
      elapsed_secs: 2,
      speed: null,
      text: "",
      segments: 0,
      error_code: "engine_failed",
      error: "boom",
    };
    const empty: TranscribeCompareResult = {
      ...failed,
      model_id: "gigaam-ru",
      model_title: "GigaAM Russian",
      ok: true,
      error_code: null,
      error: null,
    };
    act(() => useTranscribeCompare.setState({ results: [failed, empty] }));
    const cards = screen.getAllByTestId("transcribe-compare-result");
    expect(cards).toHaveLength(2);
    expect(cards[0]).toHaveTextContent("The recognition engine stopped with an error.");
    expect(within(cards[0] as HTMLElement).queryByRole("button")).toBeNull();
    expect(cards[1]).toHaveTextContent("No speech was found.");
    expect(within(cards[1] as HTMLElement).getByRole("button", { name: /^Use for/ })).toBeEnabled();
  });

  it("shows the failure of the whole comparison", () => {
    installMock();
    readyStatus();
    render(<ComparePanel />);
    act(() =>
      useTranscribeCompare.setState({ failure: { message: "raw", code: "engine_missing" } }),
    );
    expect(screen.getByText("The recognition engine is not installed.")).toBeInTheDocument();
  });

  it("marks the model already chosen for a language and lets it be reset", async () => {
    installMock();
    readyStatus();
    useTranscribeSetup.setState({
      settings: {
        ...useTranscribeSetup.getState().settings,
        model_preferences: { ru: "gigaam-ru" },
      },
    });
    render(
      <>
        <ComparePanel />
        <ModelPreferencesPanel />
      </>,
    );
    act(() =>
      useTranscribeCompare.setState({
        results: [
          {
            model_id: "gigaam-ru",
            model_title: "GigaAM Russian",
            ok: true,
            elapsed_secs: 1,
            speed: 2,
            text: "hello",
            segments: 1,
            error_code: null,
            error: null,
          },
        ],
      }),
    );
    expect(screen.getByRole("button", { name: /^Used for Russian/ })).toBeDisabled();
    expect(await screen.findByText("Your choice")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Reset" }));
    expect(useTranscribeSetup.getState().settings.model_preferences).toEqual({});
    expect(screen.getByRole("button", { name: /^Use for Russian/ })).toBeEnabled();
  });

  it("says no language has a model before the tools are read", () => {
    installMock();
    render(<ModelPreferencesPanel />);
    expect(screen.getByText("No model is installed for any language yet.")).toBeInTheDocument();
  });
});

const typeInto = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });

function fillValidModel() {
  typeInto("Identifier", "my-model");
  typeInto("Title", "My model");
  typeInto("Model kind", "whisper");
  typeInto("Engine backend", "whisper");
  typeInto("Hugging Face repository", "owner/name");
  typeInto("File", "model.gguf");
  typeInto("Memory needed, MB", "900");
  typeInto("Licence", "MIT");
}

describe("AddModelPanel", () => {
  it("shows nothing wrong until the first press, then every field that is wrong", async () => {
    const mock = installMock();
    render(<AddModelPanel />);
    expect(screen.queryByTestId("transcribe-add-errors")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Add model" }));
    const errors = screen.getByTestId("transcribe-add-errors");
    expect(within(errors).getAllByRole("listitem")).toHaveLength(8);
    expect(errors).toHaveTextContent("Give the model a title.");
    expect(errors).toHaveTextContent("Name the model kind.");
    expect(errors).toHaveTextContent("Memory must be a whole number above zero.");
    expect(errors).toHaveTextContent("Name the licence.");
    expect(screen.getByLabelText("Hugging Face repository")).toHaveAttribute(
      "aria-invalid",
      "true",
    );
    expect(callsOf(mock, "add_local_transcribe_model")).toHaveLength(0);
  });

  it("clears an error as soon as its field is put right", async () => {
    installMock();
    render(<AddModelPanel />);
    await userEvent.click(screen.getByRole("button", { name: "Add model" }));
    typeInto("Title", "Fine");
    expect(screen.getByTestId("transcribe-add-errors")).not.toHaveTextContent(
      "Give the model a title.",
    );
    expect(screen.getByLabelText("Title")).not.toHaveAttribute("aria-invalid");
  });

  it.each([
    ["Identifier", "Bad Id", "The identifier must start"],
    ["Hugging Face repository", "owner", "owner/name"],
    ["File", "weights.txt", "The file must end in .gguf or .bin"],
    ["Languages", "russian", "two-letter codes"],
    ["Memory needed, MB", "0", "whole number above zero"],
  ])("refuses %s of %s", async (label, value, message) => {
    const mock = installMock();
    render(<AddModelPanel />);
    fillValidModel();
    typeInto(label, value);
    await userEvent.click(screen.getByRole("button", { name: "Add model" }));
    expect(screen.getByTestId("transcribe-add-errors")).toHaveTextContent(message);
    expect(callsOf(mock, "add_local_transcribe_model")).toHaveLength(0);
  });

  it("refuses a checksum that is not 64 hex digits and takes an upper-case one in lower case", async () => {
    const mock = installMock();
    render(<AddModelPanel />);
    fillValidModel();
    typeInto("SHA-256 (optional)", "abc");
    await userEvent.click(screen.getByRole("button", { name: "Add model" }));
    expect(screen.getByTestId("transcribe-add-errors")).toBeInTheDocument();
    typeInto("SHA-256 (optional)", "F".repeat(64));
    typeInto("Languages", "ru, en");
    await userEvent.click(screen.getByRole("checkbox", { name: "The model accepts hotwords" }));
    await userEvent.click(screen.getByRole("button", { name: "Add model" }));
    await waitFor(() => expect(callsOf(mock, "add_local_transcribe_model")).toHaveLength(1));
    expect(callsOf(mock, "add_local_transcribe_model")[0]?.args.entry).toMatchObject({
      sha256: "f".repeat(64),
      languages: ["ru", "en"],
      hotwords: true,
      approx_ram_mb: 900,
    });
  });

  it("adds the model, clears the form, shows the new list and says so", async () => {
    const mock = installMock();
    useTranscribeSetup.setState({
      settings: { ...useTranscribeSetup.getState().settings, tools_dir: "D:\\tools" },
    });
    render(<AddModelPanel />);
    fillValidModel();
    await userEvent.click(screen.getByRole("button", { name: "Add model" }));
    await waitFor(() => expect(useTranscribeSetup.getState().status).not.toBeNull(), TIMEOUT);
    expect(callsOf(mock, "add_local_transcribe_model")[0]?.args.toolsDir).toBe("D:\\tools");
    expect(
      useTranscribeSetup.getState().status?.models.some((model) => model.id === "my-model"),
    ).toBe(true);
    expect(toasts().map((toast) => toast.titleKey)).toContain("transcribe.add.done");
    expect(screen.getByLabelText("Identifier")).toHaveValue("");
    expect(screen.queryByTestId("transcribe-add-errors")).toBeNull();
  });

  it("keeps what was typed and tells the person when the backend refuses", async () => {
    installMock({
      overrides: {
        add_local_transcribe_model: () => {
          throw { message: "The id is taken", code: "unheard_of" };
        },
      },
    });
    render(<AddModelPanel />);
    fillValidModel();
    await userEvent.click(screen.getByRole("button", { name: "Add model" }));
    await waitFor(() =>
      expect(toasts().find((toast) => toast.titleKey === "transcribe.add.failed")?.detail).toBe(
        "The id is taken",
      ),
    );
    expect(screen.getByLabelText("Identifier")).toHaveValue("my-model");
    expect(screen.getByRole("button", { name: "Add model" })).toBeEnabled();
  });

  it("cannot be pressed while the module is busy", () => {
    installMock();
    render(<AddModelPanel />);
    act(() => useTranscribeCompare.setState({ running: true }));
    expect(screen.getByRole("button", { name: "Add model" })).toBeDisabled();
  });
});

const job = (patch: Partial<TranscribeJobResult> = {}): TranscribeJobResult => ({
  job: 1,
  status: "done",
  outputs: [
    { kind: "markdown", path: "C:\\out\\batch\\1\\a.md" },
    { kind: "pdf", path: "C:\\out\\batch\\1\\a.pdf" },
  ],
  error_code: null,
  error: null,
  warnings: [],
  device_used: "auto",
  elapsed_secs: 12,
  duration_secs: 60,
  speakers: 2,
  segments: 5,
  ...patch,
});

const report = (
  jobs: TranscribeJobResult[],
  patch: Partial<TranscribeReport> = {},
): TranscribeReport => ({
  schema_version: 1,
  started_utc: "2026-12-10T12:00:00Z",
  finished_utc: "2026-12-10T12:01:30Z",
  batch_folder: "C:\\out\\batch",
  jobs,
  cancelled: false,
  ...patch,
});

describe("ResultSlide", () => {
  it("shows the counts, the span of time and the folder, with each job's name from the run", () => {
    installMock();
    render(<ResultSlide />);
    act(() => {
      useTranscribeRun.setState({
        phase: "finished",
        report: report([job(), job({ job: 2, status: "failed", error_code: "write_failed" })]),
        view: {
          ...useTranscribeRun.getState().view,
          jobs: [
            { ...blankView(1), name: "talk.mp3" },
            { ...blankView(2), name: "call.mp4" },
          ],
        },
      });
    });
    const result = screen.getByTestId("transcribe-result");
    expect(result).toHaveTextContent("Started 2026-12-10 12:00:00 UTC");
    expect(result).toHaveTextContent("00:01:30");
    const jobs = within(result).getAllByTestId("transcribe-result-job");
    expect(jobs[0]).toHaveTextContent("talk.mp3");
    expect(jobs[1]).toHaveTextContent("call.mp4");
    expect(jobs[1]).toHaveTextContent("The result files could not be written.");
    expect(jobs[1]).toHaveTextContent("Failed");
    expect(screen.getByTestId("transcribe-batch-folder")).toHaveTextContent("C:\\out\\batch");
  });

  it("names a job by its number when the run view has forgotten it", () => {
    installMock();
    render(<ResultSlide />);
    act(() => useTranscribeRun.setState({ phase: "finished", report: report([job({ job: 7 })]) }));
    expect(screen.getByText("#7")).toBeInTheDocument();
  });

  it("says why each failed or skipped file did not finish, falling back to the backend's text", () => {
    installMock();
    render(<ResultSlide />);
    act(() =>
      useTranscribeRun.setState({
        phase: "finished",
        report: report([
          job({ job: 1, status: "skipped", outputs: [], error_code: "no_audio", warnings: [] }),
          job({
            job: 2,
            status: "failed",
            outputs: [],
            error_code: "brand_new",
            error: "backend words",
          }),
          job({ job: 3, status: "failed", outputs: [], error_code: null, error: "plain words" }),
          job({ job: 4, status: "cancelled", outputs: [] }),
        ]),
      }),
    );
    const jobs = screen.getAllByTestId("transcribe-result-job");
    expect(jobs[0]).toHaveTextContent("Skipped");
    expect(jobs[0]).toHaveTextContent("The file has no audio track.");
    expect(jobs[1]).toHaveTextContent("backend words");
    expect(jobs[2]).toHaveTextContent("plain words");
    expect(jobs[3]).toHaveTextContent("Cancelled");
    expect(within(jobs[3] as HTMLElement).queryByRole("button")).toBeNull();
  });

  it("shows warnings in words and keeps a detail after the colon", () => {
    installMock();
    render(<ResultSlide />);
    act(() =>
      useTranscribeRun.setState({
        phase: "finished",
        report: report([
          job({ warnings: ["gpu_failed_retried_on_cpu", "pdf_failed: timeout", "odd"] }),
        ]),
      }),
    );
    const only = screen.getByTestId("transcribe-result-job");
    expect(only).toHaveTextContent("(timeout)");
    expect(only).toHaveTextContent("odd");
    expect(within(only).getAllByRole("generic", { hidden: true }).length).toBeGreaterThan(0);
  });

  it("counts every outcome, and says a cancelled run kept only what it finished", () => {
    installMock();
    render(<ResultSlide />);
    act(() =>
      useTranscribeRun.setState({
        phase: "finished",
        report: report(
          [
            job({ job: 1 }),
            job({ job: 2, status: "failed", outputs: [] }),
            job({ job: 3, status: "failed", outputs: [] }),
            job({ job: 4, status: "cancelled", outputs: [] }),
          ],
          { cancelled: true, batch_folder: null },
        ),
      }),
    );
    expect(screen.getByText(/The run was cancelled/)).toBeInTheDocument();
    expect(screen.queryByTestId("transcribe-batch-folder")).toBeNull();
    expect(screen.getByTestId("transcribe-result").textContent).toContain(
      "Done1Failed2Skipped0Cancelled1",
    );
  });

  it("opens a document and reveals its folder through the host", async () => {
    const mock = installMock();
    const opened: string[] = [];
    mock.openPath = (path: string) => {
      opened.push(path);
      return Promise.resolve();
    };
    render(<ResultSlide />);
    act(() => useTranscribeRun.setState({ phase: "finished", report: report([job()]) }));
    await userEvent.click(screen.getByRole("button", { name: "Open PDF" }));
    expect(opened).toEqual(["C:\\out\\batch\\1\\a.pdf"]);
    await userEvent.click(screen.getByRole("button", { name: "Show in folder" }));
    expect(mock.revealed.at(-1)).toBe("C:\\out\\batch\\1");
    await userEvent.click(screen.getByRole("button", { name: "Open folder" }));
    expect(mock.revealed.at(-1)).toBe("C:\\out\\batch");
  });

  it("tells the person when a document cannot be opened", async () => {
    const mock = installMock();
    mock.openPath = () => Promise.reject({ message: "no program for it" });
    render(<ResultSlide />);
    act(() => useTranscribeRun.setState({ phase: "finished", report: report([job()]) }));
    await userEvent.click(screen.getByRole("button", { name: "Open Markdown" }));
    await waitFor(() =>
      expect(toasts().some((toast) => toast.detail === "no program for it")).toBe(true),
    );
  });

  it("shows a failed run with the backend's code in words, or a plain sentence", () => {
    installMock();
    render(<ResultSlide />);
    act(() =>
      useTranscribeRun.setState({
        phase: "finished",
        report: null,
        failure: { message: "x", code: "non_ascii_tools" },
      }),
    );
    expect(screen.getByRole("alert")).toHaveTextContent("non-Latin characters");
    act(() => useTranscribeRun.setState({ failure: null }));
    expect(screen.getByRole("alert")).toHaveTextContent("The transcription did not finish.");
  });

  it("shows nothing but the empty message while a run is still going", () => {
    installMock();
    render(<ResultSlide />);
    act(() => useTranscribeRun.setState({ phase: "running", report: report([job()]) }));
    expect(screen.getByText("No transcription has finished yet.")).toBeInTheDocument();
    expect(screen.queryByTestId("transcribe-result")).toBeNull();
  });
});

function blankView(jobNumber: number) {
  return {
    job: jobNumber,
    name: "",
    stage: "done" as const,
    reached: 6,
    percent: 100,
    processedSecs: null,
    durationSecs: 60,
    modelTitle: "",
    language: "ru",
    cpuFallback: false,
    pid: null,
    process: null,
    result: null,
  };
}

const sample = (patch: Partial<TranscribeResourceSample> = {}): TranscribeResourceSample => ({
  at_unix_ms: 1,
  cpu_percent: 42,
  logical_cpus: 8,
  memory_total_bytes: 16 * 1024 ** 3,
  memory_available_bytes: 4 * 1024 ** 3,
  gpu_percent: null,
  gpu_memory_bytes: null,
  processes: [],
  ...patch,
});

describe("ResourcesPanel", () => {
  it("waits for the first measurement", () => {
    installMock();
    render(<ResourcesPanel />);
    expect(screen.getByText("Waiting for the first measurement…")).toBeInTheDocument();
    expect(screen.queryByTestId("transcribe-gauge-cpu")).toBeNull();
  });

  it("shows processor and memory and no graphics card where there is none", () => {
    installMock();
    render(<ResourcesPanel />);
    act(() =>
      useTranscribeRun.setState({
        resources: {
          latest: sample(),
          cpu: [42],
          memory: [75],
          gpu: [null],
        },
      }),
    );
    expect(screen.getByTestId("transcribe-gauge-cpu")).toHaveTextContent("42%");
    expect(screen.getByTestId("transcribe-gauge-cpu")).toHaveTextContent("8 logical cores");
    expect(screen.getByTestId("transcribe-gauge-memory")).toHaveTextContent("75%");
    expect(screen.queryByTestId("transcribe-gauge-gpu")).toBeNull();
    expect(screen.queryAllByTestId("transcribe-process")).toHaveLength(0);
  });

  it("shows a dash for what the machine could not measure", () => {
    installMock();
    render(<ResourcesPanel />);
    act(() =>
      useTranscribeRun.setState({
        resources: {
          latest: sample({
            cpu_percent: null,
            memory_total_bytes: null,
            memory_available_bytes: null,
          }),
          cpu: [null],
          memory: [null],
          gpu: [null],
        },
      }),
    );
    expect(screen.getByTestId("transcribe-gauge-cpu")).toHaveTextContent("–");
    expect(screen.getByTestId("transcribe-gauge-memory")).toHaveTextContent("–");
  });

  it("shows the graphics card when one reports, with its memory when known", () => {
    installMock();
    render(<ResourcesPanel />);
    act(() =>
      useTranscribeRun.setState({
        resources: {
          latest: sample({ gpu_percent: 66, gpu_memory_bytes: 2 * 1024 ** 3 }),
          cpu: [42],
          memory: [75],
          gpu: [66],
        },
      }),
    );
    expect(screen.getByTestId("transcribe-gauge-gpu")).toHaveTextContent("66%");
    expect(screen.getByTestId("transcribe-gauge-gpu")).toHaveTextContent("2");
    act(() =>
      useTranscribeRun.setState({
        resources: {
          latest: sample({ gpu_percent: 10, gpu_memory_bytes: null }),
          cpu: [1],
          memory: [1],
          gpu: [10],
        },
      }),
    );
    expect(screen.getByTestId("transcribe-gauge-gpu")).toHaveTextContent("10%");
  });

  it("lists each process with the file it belongs to", () => {
    installMock();
    render(<ResourcesPanel />);
    act(() =>
      useTranscribeRun.setState({
        view: {
          ...useTranscribeRun.getState().view,
          jobs: [{ ...blankView(1), name: "talk.mp3" }],
        },
        resources: {
          latest: sample({
            processes: [
              { job: 1, pid: 10, kind: "engine", cpu_percent: 80, memory_bytes: 1024 ** 3 },
              { job: 9, pid: 11, kind: "ffmpeg", cpu_percent: null, memory_bytes: null },
            ],
          }),
          cpu: [42],
          memory: [75],
          gpu: [null],
        },
      }),
    );
    const rows = screen.getAllByTestId("transcribe-process");
    expect(rows[0]).toHaveTextContent("talk.mp3");
    expect(rows[0]).toHaveTextContent("Engine");
    expect(rows[0]).toHaveTextContent("80%");
    expect(rows[1]).toHaveTextContent("#9");
    expect(rows[1]).toHaveTextContent("ffmpeg");
    expect(rows[1]).toHaveTextContent("–");
  });
});

describe("LogPanel", () => {
  const lines = (count: number) =>
    Array.from({ length: count }, (_, index) => ({
      id: index + 1,
      at: Date.UTC(2026, 11, 10, 9, 5, index),
      level: index === 1 ? ("error" as const) : ("info" as const),
      job: index === 2 ? null : 1,
      message: index % 2 === 0 ? `line ${index}` : null,
      stage: index % 2 === 0 ? null : ("recognising" as const),
    }));

  it("says there is nothing yet", () => {
    installMock();
    render(<LogPanel />);
    expect(screen.getByText("Nothing yet.")).toBeInTheDocument();
    expect(screen.getByRole("log", { name: "Log" })).toBeInTheDocument();
  });

  it("shows time in UTC, the job, the level, and a stage as words", () => {
    installMock();
    render(<LogPanel />);
    act(() =>
      useTranscribeRun.setState({
        view: {
          ...useTranscribeRun.getState().view,
          jobs: [{ ...blankView(1), name: "talk.mp3" }],
          log: lines(3),
        },
      }),
    );
    const rows = screen.getAllByTestId("transcribe-log-line");
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent("09:05:00");
    expect(rows[0]).toHaveTextContent("talk.mp3");
    expect(rows[0]).toHaveTextContent("line 0");
    expect(rows[1]).toHaveAttribute("data-level", "error");
    expect(rows[1]).toHaveTextContent("Recognising");
    expect(rows[2]).toHaveTextContent("–");
    expect(screen.getByText("Times are UTC")).toBeInTheDocument();
  });

  it("offers a way back to the newest line after the reader scrolls up, and takes it", () => {
    installMock();
    render(<LogPanel />);
    act(() =>
      useTranscribeRun.setState({ view: { ...useTranscribeRun.getState().view, log: lines(30) } }),
    );
    const scroller = screen.getByRole("log");
    expect(scroller).toHaveAttribute("data-following", "true");
    Object.defineProperty(scroller, "scrollHeight", { configurable: true, value: 1000 });
    Object.defineProperty(scroller, "clientHeight", { configurable: true, value: 100 });
    scroller.scrollTop = 0;
    fireEvent.scroll(scroller);
    expect(scroller).toHaveAttribute("data-following", "false");
    fireEvent.click(screen.getByRole("button", { name: "Jump to latest" }));
    expect(scroller.scrollTop).toBe(1000);
    expect(scroller).toHaveAttribute("data-following", "true");
    expect(screen.queryByRole("button", { name: "Jump to latest" })).toBeNull();
  });

  it("keeps following the end while the reader has not scrolled away", () => {
    installMock();
    render(<LogPanel />);
    const scroller = screen.getByRole("log");
    Object.defineProperty(scroller, "scrollHeight", { configurable: true, value: 500 });
    act(() =>
      useTranscribeRun.setState({ view: { ...useTranscribeRun.getState().view, log: lines(5) } }),
    );
    expect(scroller.scrollTop).toBe(500);
  });
});

describe("OverallPanel", () => {
  it("shows the estimate as a dash until the backend gives one, then as a clock", () => {
    installMock();
    render(<OverallPanel />);
    act(() => useTranscribeRun.setState({ phase: "running", startedAt: Date.now() }));
    expect(screen.getByText("–")).toBeInTheDocument();
    act(() =>
      useTranscribeRun.setState({
        view: {
          ...useTranscribeRun.getState().view,
          overall: {
            done_percent: 40,
            elapsed_secs: 30,
            eta_secs: 3725,
            jobs_total: 3,
            jobs_done: 1,
            jobs_failed: 1,
            jobs_running: 1,
          },
        },
      }),
    );
    expect(screen.getByText("01:02:05")).toBeInTheDocument();
    expect(screen.getByTestId("transcribe-percent")).toHaveTextContent("40%");
    expect(screen.getByText("1 / 3")).toBeInTheDocument();
  });

  it("freezes the elapsed time at the backend's figure once the run is over, and disables Cancel", () => {
    installMock();
    render(<OverallPanel />);
    act(() =>
      useTranscribeRun.setState({
        phase: "finished",
        startedAt: 1,
        view: {
          ...useTranscribeRun.getState().view,
          overall: {
            done_percent: 100,
            elapsed_secs: 75,
            eta_secs: null,
            jobs_total: 1,
            jobs_done: 1,
            jobs_failed: 0,
            jobs_running: 0,
          },
        },
      }),
    );
    expect(screen.getByText("00:01:15")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeDisabled();
  });
});
