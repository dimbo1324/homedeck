import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";

import { renderApp, resetStores, slideElement } from "@/test/harness";

beforeEach(() => resetStores());

const TIMEOUT = { timeout: 5000 };
const ENGLISH =
  /(^|[^\p{L}])(Start|Cancel|Files|Console|Result|Components|Recognising|Extracting|Failed|Done|Warnings|Updates|Model|Folder|Open|Remove|Roll back)([^\p{L}]|$)/u;

function englishIn(element: HTMLElement): string | undefined {
  const own = (element.textContent ?? "").replaceAll("Program Files", "");
  return own.match(ENGLISH)?.[2];
}

async function openModule(slide: string, marker: string, tickMs = 5) {
  await renderApp(
    { tickMs },
    { language: "ru", activeModule: "transcribe", slideByModule: { transcribe: slide } },
  );
  await screen.findByTestId(marker);
}

describe("the Russian Transcription interface", () => {
  it("speaks Russian on every slide of a finished run, apart from the user's own data", async () => {
    await openModule("files", "transcribe-files-slide", 40);
    const files = slideElement("files");
    await userEvent.click(within(files).getByRole("button", { name: /Добавить файлы/ }));
    await waitFor(
      () => expect(within(files).getAllByTestId("transcribe-file")).toHaveLength(3),
      TIMEOUT,
    );
    await waitFor(
      () => expect(within(files).getByRole("button", { name: "Начать" })).toBeEnabled(),
      TIMEOUT,
    );
    expect(englishIn(files)).toBeUndefined();
    await userEvent.click(within(files).getByRole("button", { name: "Начать" }));

    const consoleSlide = await waitFor(() => slideElement("console"), TIMEOUT);
    await within(consoleSlide).findByTestId("transcribe-gauge-cpu", {}, TIMEOUT);
    expect(within(consoleSlide).getByText("Время по UTC")).toBeInTheDocument();
    expect(englishIn(consoleSlide)).toBeUndefined();

    const result = await waitFor(
      () => within(slideElement("result")).getByTestId("transcribe-result"),
      { timeout: 8000 },
    );
    expect(englishIn(result)).toBeUndefined();
    expect(
      within(result).getByText(/Браузер не найден, поэтому PDF не создан/),
    ).toBeInTheDocument();
  });

  it("speaks Russian on Components after a check for updates", async () => {
    await openModule("components", "transcribe-components");
    const slide = slideElement("components");
    await within(slide).findAllByTestId("transcribe-engine");
    await userEvent.click(within(slide).getByRole("button", { name: "Проверить обновления" }));
    await within(slide).findByTestId("transcribe-update-rows");
    expect(englishIn(slide)).toBeUndefined();
  });
});
