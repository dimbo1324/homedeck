import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import { MOCK_MEDIA_FILES, transcribeStatus } from "@/api/mock/fixtures";
import { navigate } from "@/store/navigation";
import { useTranscribeRun } from "@/store/transcribe/run";
import { useTranscribeSetup } from "@/store/transcribe/setup";
import { callsOf, renderApp, resetStores, slideElement } from "@/test/harness";

beforeEach(() => resetStores());

const TIMEOUT = { timeout: 5000 };

const SLIDE_MARKER: Record<string, string> = {
  files: "transcribe-files-slide",
  components: "transcribe-components",
};

async function openModule(slide: string, options = {}, preferences = {}) {
  const rendered = await renderApp(options, {
    activeModule: "transcribe",
    slideByModule: { transcribe: slide },
    ...preferences,
  });
  const marker = SLIDE_MARKER[slide];
  if (marker) await screen.findByTestId(marker);
  return rendered;
}

async function addThreeFiles(slide: HTMLElement) {
  await userEvent.click(within(slide).getByRole("button", { name: /Add files/ }));
  await waitFor(
    () => expect(within(slide).getAllByTestId("transcribe-file")).toHaveLength(3),
    TIMEOUT,
  );
}

describe("the module's look", () => {
  it("marks the document with its own hook only while it is active", async () => {
    await openModule("files");
    expect(document.documentElement.dataset.module).toBe("transcribe");
    act(() => navigate("pack", "project"));
    await waitFor(() => expect(document.documentElement.dataset.module).toBe("pack"));
  });
});

describe("Files", () => {
  it("lists what was added with its size, length and a per-file language", async () => {
    await openModule("files");
    const slide = slideElement("files");
    expect(
      within(slide).getByText(
        "Add audio or video files, add a folder, or drop them anywhere on this window.",
      ),
    ).toBeInTheDocument();
    await addThreeFiles(slide);
    const rows = within(slide).getAllByTestId("transcribe-file");
    expect(rows[0]).toHaveTextContent("interview.mp3");
    expect(rows[0]).toHaveTextContent("00:09:00");
    expect(within(rows[0] as HTMLElement).getByRole("combobox")).toBeInTheDocument();
    await waitFor(
      () => expect(within(slide).getByTestId("transcribe-summary")).toHaveTextContent("3 files"),
      TIMEOUT,
    );
    expect(within(slide).getByRole("button", { name: "Start" })).toBeEnabled();
  });

  it("removes a file and brings it back", async () => {
    await openModule("files");
    const slide = slideElement("files");
    await addThreeFiles(slide);
    await userEvent.click(
      within(slide).getByRole("button", { name: "Remove interview.mp3 from the list" }),
    );
    expect(within(slide).getAllByTestId("transcribe-file")).toHaveLength(2);
    await userEvent.click(within(slide).getByRole("button", { name: "Bring back 1 removed" }));
    expect(within(slide).getAllByTestId("transcribe-file")).toHaveLength(3);
  });

  it("takes files dropped on the window while the module is active", async () => {
    const { mock } = await openModule("files");
    act(() => mock.dragDrop("drop", [MOCK_MEDIA_FILES[0] as string, "C:\\Recordings\\notes.txt"]));
    const slide = slideElement("files");
    await waitFor(
      () => expect(within(slide).getAllByTestId("transcribe-file")).toHaveLength(2),
      TIMEOUT,
    );
    expect(within(slide).getByText("Not audio or video")).toBeInTheDocument();
  });

  it("offers the language list with the five main ones first and takes a free code", async () => {
    await openModule("files");
    const slide = slideElement("files");
    const select = within(slide).getByRole("combobox", { name: "Recording language" });
    const options = within(select)
      .getAllByRole("option")
      .map((option) => option.getAttribute("value"));
    expect(options.slice(0, 5)).toEqual(["ru", "en", "de", "es", "pt"]);
    await userEvent.type(within(slide).getByLabelText("Other, two letters"), "fr");
    await waitFor(() => expect(useTranscribeSetup.getState().settings.language).toBe("fr"));
  });

  it("starts on standard speech detection without clean-up and remembers both choices", async () => {
    await openModule("files");
    const slide = slideElement("files");
    const group = within(slide).getByRole("radiogroup", { name: "Speech detection" });
    expect(within(group).getByRole("radio", { name: "Standard" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(within(slide).getByText(/The engine's own setting/)).toBeInTheDocument();
    await userEvent.click(within(group).getByRole("radio", { name: "Sensitive" }));
    await waitFor(() =>
      expect(useTranscribeSetup.getState().settings.speech_detection).toBe("sensitive"),
    );
    expect(within(slide).getByText(/Keeps quiet and short phrases/)).toBeInTheDocument();
    await userEvent.click(within(group).getByRole("radio", { name: "Off" }));
    await waitFor(() =>
      expect(useTranscribeSetup.getState().settings.speech_detection).toBe("off"),
    );

    const clean = within(slide).getByRole("switch", { name: /^Clean up the audio/ });
    expect(clean).toHaveAttribute("aria-checked", "false");
    await userEvent.click(clean);
    await waitFor(() => expect(useTranscribeSetup.getState().settings.clean_audio).toBe(true));
    expect(clean).toHaveAttribute("aria-checked", "true");
  });

  it("explains audio tracks of films beside the track number", async () => {
    await openModule("files");
    const slide = slideElement("files");
    expect(within(slide).getByText(/A film often has several tracks/)).toBeInTheDocument();
  });

  it("lists the models that fit the language, plus Automatic", async () => {
    await openModule("files");
    const slide = slideElement("files");
    const model = await within(slide).findByRole("combobox", { name: /^Model/ });
    await waitFor(() => expect(within(model).getAllByRole("option").length).toBeGreaterThan(1));
    expect(
      within(model)
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual(["Automatic: GigaAM Russian", "Whisper Large", "GigaAM Russian"]);
  });

  it("explains what is missing and links to Components when the tools are not ready", async () => {
    const status = transcribeStatus();
    status.ready = false;
    status.ffmpeg = { path: null, version: null };
    await openModule("files", { overrides: { transcribe_status: () => status } });
    const slide = slideElement("files");
    const missing = await within(slide).findByTestId("transcribe-missing");
    expect(missing).toHaveTextContent("ffmpeg or ffprobe");
    await addThreeFiles(slide);
    expect(within(slide).getByRole("button", { name: "Start" })).toBeDisabled();
    await userEvent.click(within(slide).getByRole("button", { name: "Open Components" }));
    await waitFor(() => expect(slideElement("components")).toBeInTheDocument());
  });

  it("warns when the parallel jobs do not fit in memory", async () => {
    await openModule("files");
    const slide = slideElement("files");
    await addThreeFiles(slide);
    const slider = within(slide).getByRole("slider", { name: "Parallel jobs" });
    expect(slider).toHaveValue("1");
    fireEvent.change(slider, { target: { value: "10" } });
    await waitFor(() => expect(slider).toHaveValue("10"));
    expect(
      await within(slide).findByText(/more memory than the computer has free/),
    ).toBeInTheDocument();
  });
});

describe("a whole run through the slides", () => {
  it("starts from Files, shows the Console and ends on the Result", async () => {
    const { mock } = await openModule("files", { tickMs: 120 });
    const files = slideElement("files");
    await addThreeFiles(files);
    await waitFor(
      () => expect(within(files).getByRole("button", { name: "Start" })).toBeEnabled(),
      TIMEOUT,
    );
    await userEvent.click(within(files).getByRole("button", { name: "Start" }));

    const consoleSlide = await waitFor(() => slideElement("console"), TIMEOUT);
    await waitFor(() => {
      expect(within(consoleSlide).getAllByTestId("transcribe-job")).toHaveLength(3);
      expect(within(consoleSlide).getAllByTestId("tx-seg")).toHaveLength(3);
      expect(within(consoleSlide).getByRole("button", { name: "Cancel" })).toBeEnabled();
    }, TIMEOUT);

    const result = await waitFor(
      () => within(slideElement("result")).getByTestId("transcribe-result"),
      {
        timeout: 20000,
      },
    );
    expect(within(result).getAllByTestId("transcribe-result-job")).toHaveLength(3);
    expect(within(result).getByTestId("transcribe-batch-folder")).toHaveTextContent(
      "transcription_2026-12-10",
    );
    expect(
      within(result).getByText(/No browser was found, so no PDF was made/),
    ).toBeInTheDocument();
    expect(callsOf(mock, "start_transcription")).toHaveLength(1);

    await userEvent.click(within(result).getByRole("button", { name: "Open folder" }));
    expect(mock.revealed.at(-1)).toContain("transcription_2026-12-10");
    const first = within(result).getAllByTestId("transcribe-result-job")[0] as HTMLElement;
    expect(within(first).getAllByRole("button", { name: /^Open / }).length).toBe(4);
  }, 40_000);

  it("asks before cancelling and keeps going when told so", async () => {
    await openModule("files", { tickMs: 40 });
    const files = slideElement("files");
    await addThreeFiles(files);
    await waitFor(
      () => expect(within(files).getByRole("button", { name: "Start" })).toBeEnabled(),
      TIMEOUT,
    );
    await userEvent.click(within(files).getByRole("button", { name: "Start" }));
    const consoleSlide = await waitFor(() => slideElement("console"), TIMEOUT);
    await userEvent.click(within(consoleSlide).getByRole("button", { name: "Cancel" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Cancel the transcription?" });
    await userEvent.click(within(dialog).getByRole("button", { name: "Keep going" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(useTranscribeRun.getState().cancelling).toBe(false);

    await userEvent.click(within(consoleSlide).getByRole("button", { name: "Cancel" }));
    await userEvent.click(
      within(await screen.findByRole("alertdialog")).getByRole("button", {
        name: "Cancel the run",
      }),
    );
    await waitFor(() => expect(useTranscribeRun.getState().phase).toBe("finished"), {
      timeout: 8000,
    });
    expect(useTranscribeRun.getState().report?.cancelled).toBe(true);
  });

  it("shows resources without a GPU row when the machine has none", async () => {
    await openModule("files", { tickMs: 40 });
    const files = slideElement("files");
    await addThreeFiles(files);
    await userEvent.click(within(files).getByRole("radio", { name: "Processor only" }));
    await waitFor(
      () => expect(within(files).getByRole("button", { name: "Start" })).toBeEnabled(),
      TIMEOUT,
    );
    await userEvent.click(within(files).getByRole("button", { name: "Start" }));
    const consoleSlide = await waitFor(() => slideElement("console"), TIMEOUT);
    await within(consoleSlide).findByTestId("transcribe-gauge-cpu", {}, TIMEOUT);
    expect(within(consoleSlide).getByTestId("transcribe-gauge-memory")).toBeInTheDocument();
    expect(within(consoleSlide).queryByTestId("transcribe-gauge-gpu")).toBeNull();
    expect(
      (await within(consoleSlide).findAllByTestId("transcribe-process", {}, TIMEOUT)).length,
    ).toBeGreaterThan(0);
  });

  it("shows a GPU row, UTC log times and the stage in words when a card is present", async () => {
    await openModule("files", { tickMs: 40 });
    const files = slideElement("files");
    await addThreeFiles(files);
    await waitFor(
      () => expect(within(files).getByRole("button", { name: "Start" })).toBeEnabled(),
      TIMEOUT,
    );
    await userEvent.click(within(files).getByRole("button", { name: "Start" }));
    const consoleSlide = await waitFor(() => slideElement("console"), TIMEOUT);
    await within(consoleSlide).findByTestId("transcribe-gauge-gpu", {}, TIMEOUT);
    expect(within(consoleSlide).getByText("Times are UTC")).toBeInTheDocument();
    const line = (
      await within(consoleSlide).findAllByTestId("transcribe-log-line", {}, TIMEOUT)
    )[0];
    expect(line?.textContent).toMatch(/^\d{2}:\d{2}:\d{2}/);
    expect(within(consoleSlide).getAllByTestId("transcribe-job-stage")[0]?.textContent).toMatch(
      /Extracting audio|Loading the model|Detecting speech|Recognising|Waiting/,
    );
  });
});

describe("Console and Result with nothing to show", () => {
  it("say so", async () => {
    await openModule("console");
    expect(within(slideElement("console")).getByText("Nothing is running.")).toBeInTheDocument();
    act(() => navigate("transcribe", "result"));
    await waitFor(() =>
      expect(
        within(slideElement("result")).getByText("No transcription has finished yet."),
      ).toBeInTheDocument(),
    );
  });

  it("shows a run that failed as a sentence, not a report", async () => {
    await openModule("result");
    act(() =>
      useTranscribeRun.setState({
        phase: "finished",
        report: null,
        failure: { message: "x", code: "engine_missing" },
      }),
    );
    expect(await within(slideElement("result")).findByRole("alert")).toHaveTextContent(
      "The recognition engine is not installed.",
    );
  });
});

describe("Components", () => {
  it("shows the folder, engines, models, companions and other tools", async () => {
    await openModule("components");
    const slide = slideElement("components");
    expect(await within(slide).findAllByTestId("transcribe-engine")).toHaveLength(2);
    expect(within(slide).getAllByTestId("transcribe-model")).toHaveLength(3);
    expect(within(slide).getAllByTestId("transcribe-companion")).toHaveLength(2);
    const [gpu] = within(slide).getAllByTestId("transcribe-engine");
    expect(gpu).toHaveTextContent("previous 0.4.1");
    expect(gpu).toHaveTextContent("Managed by homedeck");
    expect(within(slide).getByTestId("path-Folder")).toHaveTextContent("transcribe-tools");
    expect(within(slide).getByText("Browser for PDF")).toBeInTheDocument();
  });

  it("rolls an engine back", async () => {
    const { mock } = await openModule("components");
    const slide = slideElement("components");
    const [gpu] = await within(slide).findAllByTestId("transcribe-engine");
    await userEvent.click(within(gpu as HTMLElement).getByRole("button", { name: "Roll back" }));
    await waitFor(() =>
      expect(within(slide).getAllByTestId("transcribe-engine")[0]).not.toHaveTextContent(
        "previous 0.4.1",
      ),
    );
    expect(callsOf(mock, "rollback_transcribe_component")[0]?.args.target).toEqual({
      kind: "engine",
      build: "gpu",
    });
  });

  it("warns about a tools folder with non-Latin characters", async () => {
    const status = transcribeStatus();
    status.tools_dir_ascii = false;
    status.ready = false;
    await openModule("components", { overrides: { transcribe_status: () => status } });
    expect(
      await within(slideElement("components")).findByText(/non-Latin characters/),
    ).toBeInTheDocument();
  });

  it("never touches the network until the update button is pressed, then walks the update", async () => {
    const { mock } = await openModule("components", { tickMs: 5 });
    const slide = slideElement("components");
    await within(slide).findAllByTestId("transcribe-engine");
    expect(
      within(slide).getByText(/only part of this module that uses the network/),
    ).toBeInTheDocument();
    expect(callsOf(mock, "check_transcribe_updates")).toHaveLength(0);

    await userEvent.click(within(slide).getByRole("button", { name: "Check for updates" }));
    const rows = await within(slide).findByTestId("transcribe-update-rows");
    expect(rows).toHaveTextContent("Engine: Graphics card build");
    expect(rows).toHaveTextContent("0.4.2 → 0.5.0");
    expect(rows).toHaveTextContent("11111111 → 22222222");
    expect(within(slide).getByTestId("transcribe-news")).toHaveTextContent(
      "https://huggingface.co/example/whisper-turbo-gguf",
    );
    expect(within(slide).getByText("Checked 2026-12-10 12:00:00 UTC")).toBeInTheDocument();

    await userEvent.click(within(slide).getByRole("button", { name: "Update selected (3)" }));
    await waitFor(
      () => expect(within(slide).getByTestId("transcribe-update-result")).toBeInTheDocument(),
      {
        timeout: 8000,
      },
    );
    expect(within(slide).getByTestId("transcribe-update-result")).toHaveTextContent(
      "Graphics card build",
    );
    expect(callsOf(mock, "start_transcribe_update")).toHaveLength(1);
  });

  it("validates a model entered by hand before sending it, then adds and removes it", async () => {
    const { mock } = await openModule("components");
    const slide = slideElement("components");
    await within(slide).findAllByTestId("transcribe-model");
    await userEvent.click(within(slide).getByRole("button", { name: "Add model" }));
    const errors = within(slide).getByTestId("transcribe-add-errors");
    expect(errors).toHaveTextContent("The repository must look like owner/name.");
    expect(errors).toHaveTextContent("The file must end in .gguf or .bin");
    expect(callsOf(mock, "add_local_transcribe_model")).toHaveLength(0);

    const type = async (label: string, text: string) =>
      userEvent.type(within(slide).getByLabelText(label), text);
    await type("Identifier", "my-model");
    await type("Title", "My model");
    await type("Model kind", "whisper");
    await type("Engine backend", "whisper");
    await type("Hugging Face repository", "owner/name");
    await type("File", "model.gguf");
    await type("Memory needed, MB", "900");
    await type("Licence", "MIT");
    await userEvent.click(within(slide).getByRole("button", { name: "Add model" }));
    await waitFor(() => expect(within(slide).getAllByTestId("transcribe-model")).toHaveLength(4));
    expect(callsOf(mock, "add_local_transcribe_model")[0]?.args.entry).toMatchObject({
      id: "my-model",
      source: { repo: "owner/name", file: "model.gguf" },
    });

    await userEvent.click(
      within(slide).getByRole("button", { name: "Remove My model from the catalog" }),
    );
    await waitFor(() => expect(within(slide).getAllByTestId("transcribe-model")).toHaveLength(3));
  });

  it("compares models and records the best one for the language", async () => {
    await openModule("components");
    const slide = slideElement("components");
    await within(slide).findAllByTestId("transcribe-model");
    expect(within(slide).getByRole("button", { name: "Compare" })).toBeDisabled();
    await userEvent.click(within(slide).getByRole("button", { name: "Choose…" }));
    await waitFor(() =>
      expect(within(slide).getByRole("button", { name: "Compare" })).toBeEnabled(),
    );
    await userEvent.click(within(slide).getByRole("button", { name: "Compare" }));
    const results = await within(slide).findByTestId(
      "transcribe-compare-results",
      {},
      { timeout: 6000 },
    );
    await waitFor(() =>
      expect(within(results).getAllByTestId("transcribe-compare-result")).toHaveLength(2),
    );
    await userEvent.click(
      within(results).getAllByRole("button", { name: /^Use for Russian/ })[1] as HTMLElement,
    );
    expect(useTranscribeSetup.getState().settings.model_preferences).toEqual({ ru: "gigaam-ru" });
    expect(await within(slide).findByText("Your choice")).toBeInTheDocument();
  });
});
